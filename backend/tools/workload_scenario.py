"""Measure complete user journeys through the isolated MuMuNovel gateway."""
from __future__ import annotations

import json
import re
import threading
import time
import uuid
from collections import defaultdict
from contextlib import contextmanager
from datetime import datetime, timedelta, timezone

import httpx

from perf_http_bench import _percentiles
from workload_lab import MODEL_TEXT, WEB, require, stop, wait_until

TASKS = "/api/background-tasks"
BASE = ("潮水漫过石阶，远处传来渡轮的汽笛声。她把旧信折好，沿着海岸向北走去。" * 80)[:2400]


class Metrics:
    def __init__(self):
        self.samples = defaultdict(list)
        self.failures = defaultdict(int)
        self.lock = threading.Lock()

    @contextmanager
    def measure(self, key):
        start = time.perf_counter()
        try:
            yield
        except Exception:
            with self.lock:
                self.failures[key] += 1
            raise
        finally:
            with self.lock:
                self.samples[key].append((time.perf_counter() - start) * 1000)

    def windows(self):
        result = {}
        for key in ("edit", "polish"):
            values = self.samples.get(key, [])
            size = len(values) // 3
            if size:
                result[key] = [round(_percentiles(window)["p95_ms"], 3)
                               for window in (values[:size], values[-size:])]
        return result

    def summary(self, elapsed):
        requests = [ms for key, values in self.samples.items() if key.startswith("http.") for ms in values]
        failed = sum(count for key, count in self.failures.items() if key.startswith("http."))
        return {
            "seconds": round(elapsed, 3), "requests": len(requests), "http_errors": failed,
            "requests_per_second": round(len(requests) / elapsed, 2),
            "failures": dict(self.failures),
            "windows_p95_ms": self.windows(),
            "latency_ms": {key: {k: round(v, 3) for k, v in _percentiles(values).items()}
                           for key, values in self.samples.items()},
        }


def api(client, path, data=None, method=None, status=200):
    response = client.request(method or ("GET" if data is None else "POST"), path, json=data)
    require(response.status_code == status, f"HTTP {response.status_code}, expected {status}")
    result = response.json()
    require(isinstance(result, dict) and result.get("success") is not False, "business response rejected")
    return result


def probe(client):
    for route in ("/livez", "/health"):
        require(api(client, route)["status"] == "ok", route)
    for path, scope in (("/readyz", "runtime"), ("/releasez", "production_release")):
        result = api(client, path)
        require(result["status"] == "ready" and result["readiness_scope"] == scope
                and result["runtime_ready"] is True and result["release_ready"] is True, path)


def deep_link(client, project):
    path = f"/project/{project}/chapters"
    expected = (WEB / "index.html").read_bytes()
    for _ in range(2):
        response = client.get(path)
        require(response.status_code == 200 and response.content == expected, "SPA reload")
    script = re.search(rb'src="(/assets/[^"]+\.js)"', expected)
    require(script, "missing JS entry")
    src = script[1].decode()
    entry = client.get(src)
    require(entry.status_code == 200 and entry.content == (WEB / src[1:]).read_bytes(), "JS asset")


def events(response):
    require(response.status_code == 200 and response.headers.get("content-type", "").startswith(
        "text/event-stream"), "expected SSE")
    for line in response.iter_lines():
        if line.startswith("data:"):
            yield json.loads(line[5:])


def validate_stream(messages, task):
    require(messages and messages[0]["type"] == "connected", "SSE snapshot missing")
    require(all(event["task_id"] == task for event in messages), "SSE task mismatch")
    require(messages[-1]["status"] == "completed", "SSE terminal status")
    if messages[0]["status"] == "completed":
        require(len(messages) == 1, "terminal stream did not close")
    else:
        require([m["type"] for m in messages[-2:]] == ["result", "done"], "SSE result or done missing")


class Writer:
    def __init__(self, lab, index, chapters):
        self.connect(lab)
        self.account = {"username": f"writer{index:03}", "password": uuid.uuid4().hex}
        api(self.client, "/api/auth/register", self.account, status=201)
        self.login()
        settings = {"api_provider": "openai", "api_key": "local-synthetic",
                    "api_base_url": f"http://127.0.0.1:{lab.model.server_port}/v1",
                    "llm_model": "workload-model"}
        configured = api(self.client, "/api/settings", settings)
        require(configured["api_base_url"] == settings["api_base_url"] and
                configured["llm_model"] == settings["llm_model"], "unexpected model route")
        self.project = api(self.client, "/api/projects", {"title": f"潮汐 {index}", "genre": "悬疑",
                           "description": "海港旧事", "theme": "重逢"}, status=201)["id"]
        self.texts = {}
        for n in range(1, chapters + 1):
            chapter = api(self.client, "/api/chapters", {"project_id": self.project, "chapter_number": n,
                          "title": f"第{n}章", "content": BASE}, status=201)
            self.texts[chapter["id"]] = BASE
        require(len(self.texts) == chapters, "chapter creation")
        self.ids = list(self.texts)

    def connect(self, lab):
        self.client = lab.stack.enter_context(httpx.Client(base_url=lab.url, trust_env=False, timeout=20))

    def login(self):
        api(self.client, "/api/auth/local/login", self.account)
        require(api(self.client, "/api/auth/user")["username"] == self.account["username"], "login identity")

    def verify(self):
        project = api(self.client, f"/api/projects/{self.project}")
        require(project["current_words"] == sum(map(len, self.texts.values())), "project word count")
        for key, value in self.texts.items():
            require(api(self.client, f"/api/chapters/{key}")["content"] == value, "persisted text mismatch")

    def edit(self, metrics, stage, step):
        chapter = self.ids[step % len(self.ids)]
        url = f"/api/chapters/{chapter}"
        with metrics.measure("http.projects"):
            listing = api(self.client, "/api/projects")
            require([p["id"] for p in listing["items"]] == [self.project], "project scope")
        with metrics.measure("http.chapters"):
            rows = api(self.client, f"/api/chapters/project/{self.project}")
            require({c["id"] for c in rows["items"]} == set(self.ids), "chapter scope")
        with metrics.measure("http.open"):
            opened = api(self.client, url)
            require(opened["content"] == self.texts[chapter] and opened["revision"], "stale chapter")
        text = f"潮汐{stage}第{step}节" + BASE + "灯" * (step % 41)
        with metrics.measure("http.save"):
            saved = api(self.client, url, {"content": text, "expected_revision": opened["revision"]}, "PUT")
            require(saved["content"] == text and saved["word_count"] == len(text), "save mismatch")
            self.texts[chapter] = text
        with metrics.measure("http.reload"):
            require(api(self.client, url)["content"] == text, "reload mismatch")
        with metrics.measure("http.task_list"):
            require(api(self.client, TASKS + "?active_only=true")["total"] == 0, "unexpected active task")
        return text

    def polish(self, metrics, text):
        with metrics.measure("http.enqueue"):
            record = api(self.client, TASKS, {"task_type": "polish_text", "payload": {"text": text}}, status=201)
            task = record["task_id"]
        url = f"{TASKS}/{task}"
        with metrics.measure("http.sse"):
            with self.client.stream("GET", url + "/stream") as response:
                validate_stream(list(events(response)), task)
        with metrics.measure("http.result"):
            row = api(self.client, url)
            require(row["status"] == "completed" and row["result"]["original_text"] == text
                    and row["result"]["polished_text"] == MODEL_TEXT, "incorrect polish result")
            duration = datetime.fromisoformat(row["completed_at"]) - datetime.fromisoformat(row["created_at"])
            with metrics.lock:
                metrics.samples["server_task"].append(duration.total_seconds() * 1000)
        return task


def recovery(lab, writer):
    client = writer.client
    delay = (datetime.now(timezone.utc) + timedelta(minutes=5)).isoformat()
    payload = {"task_type": "polish_text", "payload": {"text": "延迟润色", "not_before": delay}}
    before = lab.model.calls
    task = api(client, lab.peer_url + TASKS, payload, status=201)["task_id"]
    require(api(client, TASKS, payload)["task_id"] == task, "duplicate admission")
    path = f"{TASKS}/{task}"
    with client.stream("GET", path + "/stream", timeout=48) as response:
        stream = events(response)
        require(next(stream)["status"] == "pending", "delayed task")
        api(client, lab.peer_url + path + "/workflow-state", {"progress": 26}, "PATCH")
        require(next(stream)["progress"] == 26, "peer progress")
        stop(lab.peer)
        start = time.perf_counter()
        resumed = next(stream)
        require(resumed["status"] == "pending" and resumed["progress"] == 0, "takeover")
        seconds = time.perf_counter() - start
    lab.peer = lab.start(int(lab.peer_url.rsplit(":", 1)[1]))
    with client.stream("GET", path + "/stream") as response:
        stream = events(response)
        require(next(stream)["status"] == "pending", "reconnect")
        api(client, lab.peer_url + path + "/cancel", {})
        require(next(stream)["status"] == "cancelled" and next(stream, None) is None, "cancel EOF")
    late = api(client, path + "/workflow-state", {"progress": 99}, "PATCH")
    require(late["status"] == "cancelled" and late["progress"] != 99 and lab.model.calls == before,
            "late progress or unexpected invocation")
    return round(seconds, 3)


def local_recovery(lab, writer):
    lab.start_local()
    writer.connect(lab)
    writer.login()
    probe(writer.client)
    before = lab.model.calls
    completed = writer.polish(Metrics(), "快照前润色")
    delay = (datetime.now(timezone.utc) + timedelta(minutes=5)).isoformat()
    payload = {"task_type": "polish_text", "payload": {"text": "快照待执行", "not_before": delay}}
    pending = api(writer.client, TASKS, payload, status=201)["task_id"]

    def persisted():
        snapshot = json.loads((lab.cwd / "data/runtime/background_tasks.json").read_text(encoding="utf-8"))
        states = {item["task_id"]: item["status"] for item in snapshot["items"]}
        return states.get(completed) == "completed" and states.get(pending) == "pending"

    wait_until(persisted, "local task snapshot")
    lab.restore()
    writer.connect(lab)
    writer.login()
    writer.verify()
    saved = api(writer.client, f"{TASKS}/{completed}")
    interrupted = api(writer.client, f"{TASKS}/{pending}")
    require(saved["status"] == "completed" and saved["result"]["polished_text"] == MODEL_TEXT
            and saved["result"]["original_text"] == "快照前润色", "snapshot result lost")
    require(interrupted["status"] == "failed" and interrupted["terminal_reason"] == "restart_required",
            "unexpected interrupted task recovery")
    writer.polish(Metrics(), "恢复后润色")
    require(lab.model.calls == before + 2, "unexpected local replay")
    probe(writer.client)
    return {"completed_preserved": True, "pending": "restart_required", "post_restore_polish": True}
