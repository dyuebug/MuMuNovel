"""Run isolated release acceptance. No target URL or business credentials are accepted."""
from __future__ import annotations

import argparse
import json
import os
import platform
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone

import psutil
import psycopg2

from workload_lab import TARGET, isolated_lab, require
from workload_scenario import Metrics, Writer, deep_link, local_recovery, probe, recovery


class ResourceSampler:
    def __init__(self, lab):
        self.processes = [psutil.Process(proc.pid) for proc in (lab.primary, lab.peer)]
        self.db = psycopg2.connect(lab.env["DATABASE_URL"], connect_timeout=5)
        self.db.autocommit = True
        self.samples = []
        self.done = threading.Event()

    def sample(self):
        with self.db.cursor() as cursor:
            while not self.done.is_set():
                cursor.execute("""SELECT count(*),count(*) FILTER (WHERE state='active')
                    FROM pg_stat_activity WHERE datname=current_database() AND pid<>pg_backend_pid()
                    AND backend_type='client backend'""")
                total, active = cursor.fetchone()
                rss = sum(p.memory_info().rss for p in self.processes)
                self.samples.append((rss, total, active))
                self.done.wait(0.25)

    def cpu(self):
        return sum(t.user + t.system for t in (p.cpu_times() for p in self.processes))

    def summary(self, elapsed, cpu):
        rss, connections, active = zip(*self.samples)
        return {"samples": len(rss), "rust_peak_rss_mib": round(max(rss) / 2**20, 2),
                "rust_mean_cpu_cores": round(cpu / elapsed, 3),
                "db_peak_sessions": max(connections), "db_peak_active": max(active)}


def validate_stage(row, users, steps):
    expected_tasks = users * (steps // 3)
    expected_requests = users * (6 * steps + 3 * (steps // 3))
    require(not row["failures"] and not row["journey_errors"], "workload errors")
    require(row["requests"] == expected_requests, "request count mismatch")
    require(row["model_calls"] == expected_tasks, "model call count mismatch")
    for name, expected in (("edit", users * steps), ("polish", expected_tasks),
                           ("model", expected_tasks), ("server_task", expected_tasks)):
        require(row["latency_ms"][name]["count"] == expected, "journey count mismatch")


def stage(lab, writers, steps, step_offset=0):
    metrics = Metrics()
    users = len(writers)
    barrier = threading.Barrier(users + 1, timeout=20)
    errors = []

    def run(writer):
        barrier.wait()
        for index in range(steps):
            with metrics.measure("edit"):
                text = writer.edit(metrics, users, step_offset + index)
            if (index + 1) % 3 == 0:
                with metrics.measure("polish"):
                    writer.polish(metrics, text)

    calls = lab.model.calls
    sampler = ResourceSampler(lab)
    try:
        with ThreadPoolExecutor(max_workers=users + 1) as pool:
            sampling = pool.submit(sampler.sample)
            futures = [pool.submit(run, writer) for writer in writers]
            try:
                cpu = sampler.cpu()
                started = time.perf_counter()
                barrier.wait()
                for future in futures:
                    if exc := future.exception():
                        errors.append(type(exc).__name__)
                elapsed = time.perf_counter() - started
                used = sampler.cpu() - cpu
            finally:
                sampler.done.set()
            sampling.result()
    finally:
        sampler.db.close()
    metrics.samples["model"] = lab.model.times[calls:]
    return {"users": users, "model_calls": lab.model.calls - calls, "journey_errors": errors,
            **metrics.summary(elapsed), **sampler.summary(elapsed, used)}


def verify_data(lab, writers, tasks):
    for writer in writers:
        writer.verify()
    bad = lab.sql("""SELECT count(*) FROM projects p WHERE current_words IS DISTINCT FROM
        (SELECT sum(word_count) FROM chapters c WHERE c.project_id=p.id)""")
    require(bad == "0", "persisted project word total mismatch")
    counts = lab.sql("""SELECT count(*), count(*) FILTER (WHERE status='completed'),
        count(*) FILTER (WHERE status='cancelled'),
        count(*) FILTER (WHERE lease_until IS NOT NULL OR replay_payload IS NOT NULL)
        FROM background_tasks""")
    require(counts == f"{tasks+1}|{tasks}|1|0", "unexpected terminal task counts")
    return {"completed": tasks, "cancelled": 1, "word_count_mismatch": 0, "residual_leases_or_replays": 0}


def run(report, levels, steps, chapters, model_delay_ms):
    with isolated_lab(model_delay_ms) as lab:
        report["build"] = lab.boot()
        with ThreadPoolExecutor(max_workers=4) as pool:
            writers = list(pool.map(lambda i: Writer(lab, i, chapters), range(max(levels))))
        client = writers[0].client
        probe(client)
        deep_link(client, writers[0].project)
        report["browser"] = lab.browser(writers[0])
        report["initial_probes_and_spa"] = True
        for writer in writers:
            writer.polish(Metrics(), writer.edit(Metrics(), 0, 0))
        require(lab.model.calls == len(writers), "warmup calls")
        print("warmup complete", flush=True)
        for users in levels:
            row = stage(lab, writers[:users], steps)
            report["stages"].append(row)
            print(users, "users", row["requests"], "requests", row["requests_per_second"],
                  "req/s", row["failures"], flush=True)
            validate_stage(row, users, steps)
            probe(client)
        expected = len(writers) + sum(levels) * (steps // 3)
        require(lab.model.calls == expected, "model calls")
        report["takeover_seconds"] = recovery(lab, writers[0])
        probe(client)
        report["database"] = verify_data(lab, writers, expected)
        report["local_recovery"] = local_recovery(lab, writers[0])
        report["events_excluded"] = True
        report["backup_restore"] = True
        report["final_probes"] = True
    report["functional_pass"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--levels", type=int, nargs="+", default=[1, 5, 10, 20])
    parser.add_argument("--steps", type=int, default=30)
    parser.add_argument("--chapters", type=int, default=12)
    parser.add_argument("--model-delay-ms", type=int, choices=(100, 200), default=200,
                        help="local model initial delay, 200 for baseline or 100 for comparison")
    args = parser.parse_args()
    if not (args.levels == sorted(set(args.levels)) and 1 <= min(args.levels) <= max(args.levels) <= 32
            and 3 <= args.steps <= 300 and args.steps % 3 == 0 and 1 <= args.chapters <= 40):
        parser.error("unique ascending levels 1..32, steps 3..300 in multiples of 3, chapters 1..40")
    if sum(args.levels) * (args.steps // 3) + max(args.levels) + 1 > 2000:
        parser.error("task count exceeds retained history; use separate runs")
    now = datetime.now(timezone.utc)
    path = TARGET / "workload" / now.strftime("acceptance-%Y%m%dT%H%M%S%fZ.json")
    path.parent.mkdir(parents=True, exist_ok=True)
    report = {"utc": now.isoformat(), "config": vars(args), "functional_pass": False,
              "system": platform.system(), "logical_cpus": os.cpu_count(),
              "performance_gate": "baseline_only", "stages": []}
    try:
        run(report, **vars(args))
    except Exception as exc:
        report["error_class"] = type(exc).__name__
        raise
    finally:
        path.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        print(path, flush=True)


if __name__ == "__main__":
    main()
