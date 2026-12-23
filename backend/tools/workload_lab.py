"""Disposable release infrastructure for the local business workload only."""
from __future__ import annotations

import hashlib
import json
import os
import shutil
import socket
import subprocess
import tempfile
import threading
import time
import uuid
from contextlib import ExitStack, contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

import httpx

ROOT = Path(__file__).resolve().parents[2]
TARGET = ROOT / "backend-rs/target"
EXE = TARGET / "release" / ("mumu-novel-backend.exe" if os.name == "nt" else "mumu-novel-backend")
WEB = TARGET / "workload/web"
HOST = "127.0.0.1"
MODEL_TEXT = "风吹过旧码头，远处的灯塔亮了起来。" * 24


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def docker(*args, env=None):
    result = subprocess.run(["docker", *args], capture_output=True, timeout=90, env=env)
    require(result.returncode == 0, f"Docker {args[0]} {args[2:3]} failed ({result.returncode})")
    return result.stdout.decode().strip()


def port():
    with socket.socket() as sock:
        sock.bind((HOST, 0))
        return sock.getsockname()[1]


def wait_until(check, name):
    for _ in range(120):
        try:
            if check():
                return
        except (OSError, httpx.TransportError):
            pass
        time.sleep(0.2)
    raise RuntimeError(f"timeout: {name}")


class LocalModel(ThreadingHTTPServer):
    request_queue_size = 64


class ModelHandler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            return self.send_error(404)
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if body.get("model") != "workload-model" or not body.get("messages"):
            return self.send_error(422)
        start = time.perf_counter()
        with self.server.lock:
            self.server.calls += 1
            self.server.starts.append(start)
        time.sleep(self.server.delay_ms / 1000)
        if body.get("stream"):
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            for i in range(0, len(MODEL_TEXT), 64):
                time.sleep(0.02)
                chunk = {"choices": [{"delta": {"content": MODEL_TEXT[i:i + 64]}}]}
                self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
            self.wfile.write(b"data: [DONE]\n\n")
        else:
            data = json.dumps({"choices": [{"message": {"role": "assistant", "content": MODEL_TEXT}}]}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(data)
        with self.server.lock:
            self.server.times.append((time.perf_counter() - start) * 1000)


@contextmanager
def model(delay_ms):
    with LocalModel((HOST, 0), ModelHandler) as server:
        server.lock = threading.Lock()
        server.delay_ms = delay_ms
        server.calls = 0
        server.starts = []
        server.times = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server
        finally:
            server.shutdown()
            thread.join()


def stop(process):
    if process.poll() is None:
        process.terminate()
        process.wait(timeout=10)


def container(stack, image, internal, *args, env=None, command=()):
    ident = docker("run", "-d", "--pull=never", "--rm", "--label", "mumu.release-workload=1",
                   "-p", f"{HOST}::{internal}",
                   *args, image, *command, env=env)
    require(len(ident) == 64 and ident.isalnum(), "unexpected container id")
    stack.callback(docker, "stop", "--timeout", "5", ident)
    address = docker("port", ident, f"{internal}/tcp")
    require(address.startswith(HOST + ":"), "unexpected docker binding")
    return ident, address


def gateway(stack, cwd, upstream):
    source = ROOT / "deploy/nginx"
    config = (source / "mumunovel-docker.conf").read_text(encoding="utf-8")
    require(config.count("server rust-backend:8001;") == 1, "gateway upstream changed")
    conf = cwd / "nginx.conf"
    conf.write_text(config.replace("rust-backend:8001", f"host.docker.internal:{upstream}"), encoding="utf-8")
    _, address = container(stack, "nginx:alpine", 80, "-v", f"{conf}:/etc/nginx/nginx.conf:ro",
                           "-v", f"{source / 'conf.d'}:/etc/nginx/conf.d:ro")
    return f"http://{address}"


class Lab:
    def __init__(self, stack, cwd, delay_ms, profile):
        self.stack = stack
        self.cwd = cwd
        self.model = stack.enter_context(model(delay_ms))
        password = uuid.uuid4().hex
        self.pg, addr = container(stack, "postgres:16", 5432, "-e", "POSTGRES_PASSWORD",
                                  "-e", "POSTGRES_DB=workload",
                                  command=("postgres", "-c", "shared_preload_libraries=pg_stat_statements")
                                  if profile else (), env={**os.environ, "POSTGRES_PASSWORD": password})
        wait_until(lambda: docker("inspect", "--format", "{{.State.Running}}", self.pg) == "true"
                   and self.db_online(), "postgres")
        self.primary_port = port()
        self.url = gateway(stack, cwd, self.primary_port)
        # 不继承业务配置、代理、模型地址或数据库连接。
        self.env = {k: v for k, v in os.environ.items()
                    if k.upper() in {"PATH", "SYSTEMROOT", "TEMP", "TMP", "WINDIR", "HOME", "USERPROFILE"}}
        self.env.update(APP_HOST=HOST, DEBUG="false", DATABASE_POOL_SIZE="20", DATABASE_INSTANCE_COUNT="2",
                        DATABASE_URL=f"postgres://postgres:{password}@{addr}/workload",
                        LOCAL_AUTH_ENABLED="true", JWT_SECRET=uuid.uuid4().hex,
                        LOCAL_AUTH_USERNAME="suiteadmin", LOCAL_AUTH_PASSWORD=uuid.uuid4().hex,
                        ENABLE_STARTUP_SCHEMA_SYNC="false", BACKGROUND_TASK_STORE="postgres",
                        STATIC_DIR=str(WEB), CORS_ORIGINS=self.url, LOG_LEVEL="warn")

    def db_online(self):
        return subprocess.run(["docker", "exec", self.pg, "pg_isready", "-h", HOST, "-U", "postgres",
                               "-d", "workload"], capture_output=True, timeout=5).returncode == 0

    def sql(self, query, database="workload"):
        return docker("exec", self.pg, "psql", "-U", "postgres", "-d", database,
                      "-v", "ON_ERROR_STOP=1", "-Atc", query)

    def cli(self, command):
        result = subprocess.run([EXE, command], cwd=self.cwd, env=self.env,
                                capture_output=True, timeout=100)
        require(result.returncode == 0, f"{command} failed, exit {result.returncode}")
        return json.loads(result.stdout)

    def start(self, number):
        proc = subprocess.Popen([EXE], env={**self.env, "APP_PORT": str(number)}, cwd=self.cwd,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.stack.callback(stop, proc)
        with httpx.Client(trust_env=False, timeout=2) as client:
            def ready():
                require(proc.poll() is None, "Rust exited during startup")
                return client.get(f"http://{HOST}:{number}/livez").status_code == 200
            wait_until(ready, "Rust")
        return proc

    def boot(self):
        self.cli("migration-executor")
        version = self.sql("SELECT version_num FROM alembic_version")
        again = self.cli("migration-executor")
        require("already_at_catalog_head" in json.dumps(again), "migration rerun not a no-op")
        self.cli("release-readiness-preflight")
        self.primary = self.start(self.primary_port)
        peer_port = port()
        self.peer = self.start(peer_port)
        self.peer_url = f"http://{HOST}:{peer_port}"
        return {"revision": version, "migration_repeat": "no-op", "preflight_exit": 0,
                "binary_sha256": hashlib.sha256(EXE.read_bytes()).hexdigest(),
                "index_sha256": hashlib.sha256((WEB / "index.html").read_bytes()).hexdigest(),
                "postgres": self.sql("SHOW server_version")}

    def browser(self, writer):
        payload = {"url": self.url, "project": writer.project, **writer.account}
        proc = subprocess.run(["node", "scripts/check-release-workload.mjs"], cwd=ROOT / "frontend",
                              input=json.dumps(payload).encode(), stdout=subprocess.PIPE, timeout=75)
        require(proc.returncode == 0, "Chromium release check failed")
        return json.loads(proc.stdout)

    def start_local(self):
        stop(self.peer)
        stop(self.primary)
        self.env.pop("BACKGROUND_TASK_STORE")
        self.env["DATABASE_INSTANCE_COUNT"] = "1"
        self.primary = self.start(self.primary_port)

    def restore(self):
        stop(self.primary)
        docker("exec", self.pg, "pg_dump", "-U", "postgres", "-Fc",
               "--exclude-table-data=background_task_events", "-f", "/tmp/workload.dump", "workload")
        docker("exec", self.pg, "createdb", "-U", "postgres", "restored")
        docker("exec", self.pg, "pg_restore", "-U", "postgres", "-e", "-d", "restored", "/tmp/workload.dump")
        for table in ("alembic_version", "users", "projects", "chapters", "background_tasks"):
            query = f"SELECT count(*),md5(string_agg(row_to_json(t)::text,'' ORDER BY row_to_json(t)::text)) FROM {table} t"
            require(self.sql(query) == self.sql(query, "restored"), f"restore mismatch: {table}")
        require(self.sql("SELECT count(*) FROM background_task_events", "restored") == "0",
                "temporary events restored")
        restored = self.cwd / "restored"
        shutil.copytree(self.cwd / "data/runtime", restored / "data/runtime")
        self.cwd = restored
        self.env["DATABASE_URL"] = self.env["DATABASE_URL"].rsplit("/", 1)[0] + "/restored"
        self.primary = self.start(self.primary_port)


@contextmanager
def isolated_lab(delay_ms=200, *, profile=False):
    require(EXE.is_file() and (WEB / "index.html").is_file(), "build release and isolated frontend first")
    require(docker("context", "inspect", "--format", "{{.Endpoints.docker.Host}}").startswith(
        ("npipe://", "unix://")) and not os.getenv("DOCKER_HOST"), "local Docker context required")
    with ExitStack() as stack:
        cwd = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="mumu-load-")))
        require(not any((parent / ".env").exists() for parent in (cwd, *cwd.parents))
                and not (cwd.parent / "backend/.env").exists(), "temp path would load .env")
        yield Lab(stack, cwd, delay_ms, profile)
