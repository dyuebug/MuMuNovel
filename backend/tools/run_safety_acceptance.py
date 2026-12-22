"""Local release, browser and network verification. Never accepts a remote target."""
import json
import subprocess
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone

import httpx

from workload_lab import ROOT, TARGET, isolated_lab, require, wait_until
from workload_scenario import TASKS, Writer, api, probe, events, validate_stream

STATS = "/api/admin/runtime-metrics"


def submit(writer, text, project="", delay=True, host=""):
    payload = {"text": text}
    if delay:
        payload["not_before"] = (datetime.now(timezone.utc) + timedelta(minutes=5)).isoformat()
    return writer.client.post(host + TASKS, json={
        "project_id": project, "task_type": "polish_text", "payload": payload,
    })


def accepted(response):
    require(response.status_code == 201, f"expected creation, got {response.status_code}")
    return response.json()["task_id"]


def rejected(response, scope):
    require(response.status_code == 429 and response.json()["scope"] == scope and
            response.json()["code"] == "task_capacity_exceeded", f"expected {scope} rejection")


def cancel(writer, task):
    require(api(writer.client, TASKS + "/" + task + "/cancel", {})["status"] == "cancelled", "cancel")


def admission(lab, writers, shared):
    a, b, c = writers
    peer = lab.peer_url if shared else ""
    first = submit(a, "first", a.project)
    task = accepted(first)
    rejected(submit(a, "other", a.project, host=peer), "project")
    second = accepted(submit(a, "second"))
    rejected(submit(a, "third", host=peer), "user")
    with ThreadPoolExecutor(max_workers=2) as pool:
        left = pool.submit(submit, b, "left")
        right = pool.submit(submit, c, "right", host=peer)
        candidates = [(b, left.result()), (c, right.result())]
    win, lose = sorted(candidates, key=lambda item: item[1].status_code)
    last = accepted(win[1])
    rejected(lose[1], "global")
    duplicate = a.client.post(peer + TASKS, content=first.request.content,
                              headers={"Content-Type": "application/json"})
    require(duplicate.status_code == 200 and duplicate.json()["task_id"] == task, "reuse")
    stats = api(a.client, STATS)["tasks"]
    require(stats["active"] == 3, "active capacity")
    cancel(a, task)
    replacement = accepted(submit(a, "released", a.project))
    for writer, item in [(a, second), (a, replacement), (win[0], last)]:
        cancel(writer, item)
    require(api(a.client, STATS)["tasks"]["active"] == 0, "capacity leak")
    return {"maximum": stats["active"], "race_status": [201, 429], "deduplication_at_capacity": 200,
            "rejected_scopes": ["project", "user", "global"], "released": True}


def check_model(writers):
    a, b, c = writers
    first = accepted(submit(a, "model 1", delay=False))
    second = accepted(submit(b, "model 2", delay=False))
    wait_until(lambda: api(a.client, STATS)["model"]["waiting"] == 1, "model queue")
    third = accepted(submit(c, "model 3", delay=False))
    wait_until(lambda: api(c.client, TASKS + "/" + third)["status"] == "failed", "queue rejection")
    peak = api(a.client, STATS)["model"]
    require(peak["in_flight"] == 1 and peak["waiting"] == 1 and peak["rejected"] >= 1, "model gate")
    for writer, task in [(a, first), (b, second)]:
        with writer.client.stream("GET", TASKS + "/" + task + "/stream") as response:
            validate_stream(list(events(response)), task)
    end = api(a.client, STATS)["model"]
    require(end["waiting"] == end["in_flight"] == 0, "model leak")
    return {"peak": peak, "end": end}


def check_model_timeout(lab, writers):
    a, b, _ = writers
    lab.model.delay_ms = 2000
    calls = lab.model.calls
    running = accepted(submit(a, "occupy slot", delay=False))
    wait_until(lambda: lab.model.calls > calls, "model started")
    queued = accepted(submit(b, "timeout", delay=False))
    wait_until(lambda: api(a.client, STATS)["model"]["waiting"] == 1, "waiting for slot")
    wait_until(lambda: api(b.client, TASKS + "/" + queued)["status"] == "failed", "model timeout")
    with a.client.stream("GET", TASKS + "/" + running + "/stream") as response:
        validate_stream(list(events(response)), running)
    stats = api(a.client, STATS)
    model = stats["model"]
    require(stats["tasks"]["limits"]["wait_seconds"] == 1 and model["rejected"] == 1 and
            lab.model.calls == calls + 1 and model["waiting"] == model["in_flight"] == 0,
            "deadline or model capacity leak")
    return {"wait_seconds": 1, "submitted": 2, "dispatched": lab.model.calls - calls, "end": model}


def check_chapter(writer, peer):
    path = "/api/chapters/" + writer.ids[1]
    base = api(writer.client, path)["revision"]
    current = api(writer.client, path, {"expected_revision": base, "content": "原稿已更新。"}, "PUT")
    require(current["revision"] != base, "version unchanged")
    changed = writer.client.post(path + "/apply-partial-regenerate", json={
        "new_text": "新", "expected_revision": base, "start_position": 0, "end_position": 1})
    require(changed.status_code == 409, "stale fragment")
    require(api(writer.client, path)["content"] == "原稿已更新。", "fragment overwrite")
    legacy = api(writer.client, path, {"content": "兼容保存"}, "PUT")
    require(legacy["content"] == "兼容保存", "legacy client")
    with ThreadPoolExecutor(max_workers=2) as pool:
        attempts = [
            pool.submit(writer.client.put, host + path, json={
                "expected_revision": legacy["revision"], "content": text,
            }) for host, text in [("", "同时写入甲"), (peer, "同时写入乙的正文")]
        ]
        win, lose = sorted((attempt.result() for attempt in attempts), key=lambda r: r.status_code)
    require(win.status_code == 200 and lose.status_code == 409 and
            lose.json()["code"] == "chapter_revision_conflict", "concurrent chapter update")
    saved = api(writer.client, path)
    require(saved["content"] == win.json()["content"] and
            saved["revision"] == win.json()["revision"], "losing write persisted")
    project = api(writer.client, "/api/projects/" + writer.project)
    require(project["current_words"] == sum(api(writer.client, "/api/chapters/" + cid)["word_count"]
                                            for cid in writer.ids), "project words after conflict")
    return {"version_change": True, "stale_fragment": 409, "legacy": 200,
            "concurrent_writes": [200, 409], "project_words_match": True}


def run():
    output = TARGET / "workload" / datetime.now(timezone.utc).strftime("safety-%Y%m%dT%H%M%S%fZ")
    output.mkdir(parents=True)
    print(output, flush=True)
    report = {"passed": False}
    try:
        with isolated_lab(1100) as lab:
            lab.env.update(TASK_MAX_ACTIVE="3", TASK_MAX_PER_USER="2", TASK_MAX_PER_PROJECT="1",
                           AI_MAX_IN_FLIGHT="1", AI_MAX_PER_PROVIDER="1", AI_MAX_WAITING="1")
            report["build"] = lab.boot()
            writers = [Writer(lab, i, 2) for i in range(3)]
            admin, user, _ = writers
            probe(admin.client)
            require(api(admin.client, "/api/auth/user")["is_admin"], "first admin")
            require(not api(user.client, "/api/auth/user")["is_admin"], "ordinary user")
            require(user.client.get(STATS).status_code == 403, "admin gate")
            with httpx.Client(base_url=lab.url, trust_env=False) as anonymous:
                require(anonymous.get(STATS).status_code == 401, "login gate")
            report["access"] = [401, 403, 200]
            report["chapter"] = check_chapter(admin, lab.peer_url)
            report["postgres"] = admission(lab, writers, True)
            report["model"] = check_model(writers)
            print("API gates passed", flush=True)
            payload = {"url": lab.url, "project": admin.project, "chapter": admin.ids[0],
                       "out": str(output), **admin.account}
            child = subprocess.run(["node", "scripts/check-safety-browser.mjs"], cwd=ROOT / "frontend",
                                   input=json.dumps(payload).encode(), timeout=140)
            require(child.returncode == 0, "browser checks failed")
            report["browser"] = json.loads((output / "network.json").read_text(encoding="utf-8"))["checks"]
            report["metrics"] = api(admin.client, STATS)
            probe(admin.client)
            lab.env["AI_WAIT_SECONDS"] = "1"
            lab.start_local()
            for writer in writers:
                writer.connect(lab)
                writer.login()
            report["local"] = admission(lab, writers, False)
            report["model_timeout"] = check_model_timeout(lab, writers)
            probe(admin.client)
        report["passed"] = True
    finally:
        (output / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        print("passed", report["passed"], flush=True)


if __name__ == "__main__":
    run()
