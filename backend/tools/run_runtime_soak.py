"""持续运行真实发布接口，所有资源由 isolated_lab 创建和回收。"""
import argparse
import json
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone

from run_release_workload import stage, validate_stage
from workload_lab import TARGET, isolated_lab, require
from workload_scenario import Writer, api, probe


def check_idle(client, host):
    data = api(client, host + "/api/admin/runtime-metrics")
    require(data["model"]["shared_quota"], "missing shared quota")
    require(data["tasks"]["active"] == data["batches"]["active"] == 0, "remaining tasks")
    require(data["model"]["in_flight"] == data["model"]["waiting"] == 0, "remaining calls")
    require(data["http"]["errors_5xx"] == data["model"]["errors"] == 0, "runtime errors")
    history = data["history"]
    require(not history["storage_error"] and not history["latest_alert"], "runtime alerts")
    return len(history["points"])


def verify(lab, writers):
    for writer in writers:
        writer.verify()
    bad = lab.sql("""SELECT count(*) FROM projects p WHERE current_words IS DISTINCT FROM
        (SELECT sum(word_count) FROM chapters c WHERE c.project_id=p.id)""")
    require(bad == "0", "project word count mismatch")
    # 超过保留上限后，按每个窗口的 SSE 终态和结果累计完成量，单独复核仍在库的记录。
    retained, dirty = map(int, lab.sql("""SELECT count(*), count(*) FILTER (
        WHERE status IS DISTINCT FROM 'completed' OR lease_until IS NOT NULL
        OR replay_payload IS NOT NULL) FROM background_tasks""").split("|"))
    expected = min(2000, lab.model.calls)
    require(retained >= expected and not dirty, "unexpected retained task state")
    # 清理器每 30 秒执行，如果正好在两轮之间结束，等待下一次清理再核对数量。
    remaining = retained
    deadline = time.monotonic() + 40
    while remaining > expected and time.monotonic() < deadline:
        time.sleep(1)
        remaining = int(lab.sql("SELECT count(*) FROM background_tasks"))
    require(remaining == expected, "retained task count after cleanup")
    return {"retained": retained, "after_cleanup": remaining,
            "invalid_terminal_rows": dirty, "verified_chapters": sum(
        len(writer.ids) for writer in writers), "word_count_mismatch": 0}


def run(report, path, seconds, users, steps):
    with isolated_lab(200) as lab:
        report["build"] = lab.boot()
        # 首位注册用户是管理员，按顺序初始化以便在两个实例上核对采样。
        writers = [Writer(lab, 0, 12)]
        with ThreadPoolExecutor(max_workers=4) as pool:
            writers.extend(pool.map(lambda i: Writer(lab, i, 12), range(1, users)))
        client = writers[0].client
        rows = report["windows"]
        while report["load_seconds"] < seconds:
            row = stage(lab, writers, steps, step_offset=steps * len(rows))
            rows.append(row)
            validate_stage(row, users, steps)
            probe(client)
            row["history_points"] = [check_idle(client, host) for host in ("", lab.peer_url)]
            report["load_seconds"] = round(report["load_seconds"] + row["seconds"], 3)
            report["requests"] += row["requests"]
            report["completed"] += row["model_calls"]
            print(len(rows), report["load_seconds"], "s", row["requests_per_second"], "req/s",
                  row["rust_peak_rss_mib"], "MiB", row["db_peak_sessions"], "sessions", flush=True)
            path.write_text(json.dumps(report, indent=2), encoding="utf-8")
        require(lab.model.calls == report["completed"], "total model calls")
        report["database"] = verify(lab, writers)
    report["passed"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", type=int, default=600)
    parser.add_argument("--users", type=int, default=20)
    parser.add_argument("--steps", type=int, default=90)
    args = parser.parse_args()
    if not (1 <= args.seconds <= 86400 and 1 <= args.users <= 32 and
            3 <= args.steps <= 300 and args.steps % 3 == 0):
        parser.error("seconds 1..86400, users 1..32, steps 3..300 in multiples of 3")
    now = datetime.now(timezone.utc)
    path = TARGET / "workload" / now.strftime("soak-%Y%m%dT%H%M%S%fZ.json")
    path.parent.mkdir(parents=True, exist_ok=True)
    print(path, flush=True)
    report = {"utc": now.isoformat(), "config": vars(args), "performance_gate": "baseline_only",
              "passed": False, "load_seconds": 0, "requests": 0, "completed": 0, "windows": []}
    try:
        run(report, path, **vars(args))
    finally:
        path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
