"""Profile only the temporary local PostgreSQL lab. Do not emit SQL, IDs or parameters."""
import argparse
import json
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from datetime import datetime, timezone

import psycopg2

from run_release_workload import stage, validate_stage
from workload_lab import TARGET, isolated_lab, require
from workload_scenario import Writer, api

STATS = "/api/admin/runtime-metrics"


def seed(cursor, archive):
    # 独立的历史数据不参与计时用户的写入。
    cursor.execute("""INSERT INTO batch_generation_tasks
        (id,project_id,user_id,start_chapter_number,chapter_count,chapter_ids,status)
        SELECT 'archive-'||i,'archive','archive',1,1,'[]','completed'
        FROM generate_series(1,50000) i""")
    cursor.execute("""INSERT INTO chapters (id,project_id,chapter_number,title,content,word_count)
        SELECT 'archive-'||i,%s,i+1,'sample','draft',5
        FROM generate_series(1,30000) i""", (archive,))
    cursor.execute("ANALYZE chapters")
    cursor.execute("ANALYZE batch_generation_tasks")


def plans(cursor, project):
    output = {}
    statements = {
        "batch_active": ("SELECT COUNT(*) FROM batch_generation_tasks WHERE status IN ('pending','running')", ()),
        "chapter_list": ("SELECT id,title,chapter_number FROM chapters WHERE project_id=%s ORDER BY chapter_number", (project,)),
        "chapter_range": ("SELECT * FROM chapters WHERE project_id=%s AND chapter_number BETWEEN 1 AND 5 ORDER BY chapter_number", (project,)),
    }
    for key, (sql, params) in statements.items():
        cursor.execute("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) " + sql, params)
        result = cursor.fetchone()[0][0]
        plan = result["Plan"]
        scan = plan
        while scan.get("Plans"):
            scan = scan["Plans"][0]
        output[key] = {"scan": scan["Node Type"], "index": scan.get("Index Name"),
                       "removed": scan.get("Rows Removed by Filter", 0),
                       "blocks": plan["Shared Hit Blocks"] + plan["Shared Read Blocks"],
                       "execution_ms": result["Execution Time"]}
    return output


def top_queries(cursor):
    # 仅在 SQL 内归类，避免导出参数、语句文本或业务字段。
    cursor.execute("""WITH categorized AS (
        SELECT CASE
            WHEN query ILIKE '%pg_advisory_xact_lock%' THEN 'admission_lock'
            WHEN query ILIKE '%pg_try_advisory_xact_lock%' THEN 'model_permit'
            WHEN query ILIKE '%pg_notify%' THEN 'task_notify'
            WHEN query ILIKE '%background_task_events%' THEN 'stream'
            WHEN query ILIKE '%background_tasks%' THEN 'tasks'
            WHEN query ILIKE '%batch_generation_tasks%' THEN 'batches'
            WHEN query ILIKE '%chapters%' THEN 'chapters'
            WHEN query ILIKE '%projects%' THEN 'projects'
            WHEN query ILIKE '%users%' THEN 'users'
            ELSE 'other' END AS area, upper(split_part(ltrim(query),' ',1)) AS verb,
            calls, total_exec_time, shared_blks_hit + shared_blks_read AS blocks
        FROM pg_stat_statements WHERE dbid=(SELECT oid FROM pg_database WHERE datname=current_database())
        AND query NOT ILIKE '%pg_stat_%')
        SELECT area, CASE WHEN verb IN ('UPDATE','INSERT','DELETE','SELECT','WITH','COMMIT','BEGIN')
            THEN verb ELSE 'other' END AS op, sum(calls)::int, sum(total_exec_time),
            sum(blocks)::bigint FROM categorized GROUP BY 1,2 ORDER BY 4 DESC""")
    return [{"area": a, "operation": op, "calls": count, "total_ms": round(ms, 3),
             "mean_ms": round(ms / count, 4), "blocks": blocks}
            for a, op, count, ms, blocks in cursor.fetchall() if count]


def wait_for_alerts(lab, writer, future):
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline and not future.done():
        metrics = api(writer.client, lab.peer_url + STATS)
        for point in metrics["history"]["points"]:
            if (point.get("oldest_wait_ms") or 0) > 1000:
                require({"数据库连接预算超配", "数据库锁等待超过一秒"} <= set(point["alerts"]),
                        "missing database alerts")
                return point
        time.sleep(.25)
    raise RuntimeError("no sustained wait in history")


def wait_probe(lab, writer, cursor, blocker, kind, *, alerts=False):
    path = "/api/chapters/" + writer.ids[0]
    current = api(writer.client, path)
    if kind == "chapter":
        blocker.execute("SELECT id FROM chapters WHERE id=%s FOR UPDATE", (writer.ids[0],))
        method, url = "PUT", path
        payload = {"title": "锁等待验证", "expected_revision": current["revision"]}
    else:
        blocker.execute("SELECT pg_advisory_xact_lock(1297435989,1)")
        method, url = "POST", "/api/background-tasks"
        payload = {"task_type": "polish_text", "payload": {"text": "等待准入", "not_before": "2090-01-01T00:00:00Z"}}
    with ThreadPoolExecutor(max_workers=1) as pool:
        start = time.monotonic()
        future = pool.submit(writer.client.request, method, url, json=payload)
        try:
            while True:
                cursor.execute("""SELECT wait_event FROM pg_stat_activity WHERE datname=current_database()
                    AND wait_event_type='Lock' AND %s=ANY(pg_blocking_pids(pid))""",
                               (blocker.connection.get_backend_pid(),))
                row = cursor.fetchone()
                if row:
                    break
                require(not future.done() and time.monotonic()-start < 3, "expected database wait")
                time.sleep(.01)
            if alerts:
                point = wait_for_alerts(lab, writer, future)
            else:
                time.sleep(.12)
            live = api(writer.client, lab.peer_url + STATS).get("database")
            if live is not None:
                require(live["lock_waiters"] >= 1 and live["oldest_wait_ms"] >= 100,
                        "admin did not see blocked request")
        finally:
            blocker.connection.rollback()
        response = future.result()
    ms = (time.monotonic()-start)*1000
    require(response.status_code == (200 if kind == "chapter" else 201), "request after lock release")
    if kind != "chapter":
        api(writer.client, url + "/" + response.json()["task_id"] + "/cancel", {})
    probe = {"wait_event": row[0], "request_ms": round(ms, 2), "status": response.status_code,
             "observed_ms": live["oldest_wait_ms"] if live else None}
    if alerts:
        probe["point"] = point
    return probe


def run_alerts():
    with isolated_lab() as lab:
        lab.env.update(DATABASE_POOL_SIZE="50", DATABASE_INSTANCE_COUNT="2")
        result = {"build": lab.boot()}
        writer = Writer(lab, 0, 2)
        with closing(psycopg2.connect(lab.env["DATABASE_URL"])) as db, \
             closing(psycopg2.connect(lab.env["DATABASE_URL"])) as lock:
            db.autocommit = True
            with db.cursor() as cursor, lock.cursor() as blocker:
                result.update(wait_probe(lab, writer, cursor, blocker, "chapter", alerts=True))
        live = api(writer.client, lab.peer_url + STATS)["database"]
        result.update(budget=live["budget"], remaining=live["lock_waiters"])
        require(result["budget"]["headroom"] == -53 and result["remaining"] == 0,
                "overcommit or lock release mismatch")
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    path = TARGET/"workload"/f"alerts-{stamp}.json"
    path.write_text(json.dumps(result, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
    print(path)


def run():
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    path = TARGET/"workload"/f"database-{stamp}.json"
    with isolated_lab(profile=True) as lab:
        lab.env.update(DATABASE_POOL_SIZE="16", AI_MAX_IN_FLIGHT="8", AI_MAX_PER_PROVIDER="8")
        report = {"build": lab.boot()}
        writers = [Writer(lab, i, 12) for i in range(8)]
        admin = writers[0]
        with closing(psycopg2.connect(lab.env["DATABASE_URL"])) as db, \
             closing(psycopg2.connect(lab.env["DATABASE_URL"])) as lock:
            db.autocommit = True
            with db.cursor() as cursor, lock.cursor() as blocker:
                cursor.execute("CREATE EXTENSION pg_stat_statements")
                seed(cursor, Writer(lab, 8, 1).project)
                report["plans"] = plans(cursor, admin.project)
                cursor.execute("SELECT pg_stat_statements_reset()")
                row = stage(lab, writers, 30)
                validate_stage(row, 8, 30)
                report["stage"] = row
                report["queries"] = top_queries(cursor)
                for writer in writers:
                    writer.verify()
                report["blocking"] = {k: wait_probe(lab, admin, cursor, blocker, k)
                                      for k in ("chapter", "admission")}
                stats = api(admin.client, STATS)
                report["pool"] = stats["database_pool"]
                report["database"] = stats.get("database")
                if report["build"]["revision"] != "20261221_shared_tasks":
                    diag = report["database"]
                    require(diag and diag["budget"]["planned"] == 50 and
                            diag["budget"]["headroom"] == 47, "pool budget")
                    require(diag["lock_waiters"] == 0 and
                            diag["admission"]["task"]["max_us"] >= 100000, "admission timings")
                    for key, plan in report["plans"].items():
                        expected = ("ix_batch_generation_active" if key == "batch_active"
                                    else "ix_chapters_project_number")
                        require(plan["index"] == expected, "expected index for " + key)
                cursor.execute("SELECT current_setting('max_connections')::int, current_setting('superuser_reserved_connections')::int")
                report["server"] = cursor.fetchone()
                cursor.execute("""SELECT count(*) FROM pg_stat_activity WHERE datname=current_database()
                                AND wait_event_type='Lock'""")
                require(cursor.fetchone()[0] == 0, "remaining lock wait")
                require(stats["tasks"]["active"] == 0, "remaining task")
    path.write_text(json.dumps(report, indent=2)+"\n", encoding="utf-8")
    print(path, flush=True)
    print(report["plans"], report["blocking"], report["queries"][:6])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--alerts", action="store_true", help="check sustained blocking and overcommit")
    if parser.parse_args().alerts:
        run_alerts()
    else:
        run()
