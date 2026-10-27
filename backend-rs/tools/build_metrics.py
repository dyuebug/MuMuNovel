"""Record comparable Cargo wall time and sampled process-tree memory.

Uses an explicitly selected target directory, never clears a developer cache,
and does not edit source files. Install psutil to include sampled peak RSS;
otherwise timing still works and memory is reported as unavailable.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import time

try:
    import psutil
except ImportError:
    psutil = None


def run(args: argparse.Namespace) -> int:
    manifest = args.manifest.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    # Apply the same debug policy to every comparison; do not compare unlike builds.
    env["CARGO_PROFILE_DEV_DEBUG"] = str(args.debug)
    env["CARGO_PROFILE_TEST_DEBUG"] = str(args.debug)
    env["CARGO_BUILD_JOBS"] = str(args.jobs)
    command = ["cargo", args.command, "--manifest-path", str(manifest), "--locked",
               "--target-dir", str(args.target_dir.resolve()), "--timings", *args.cargo_args]
    rustc = subprocess.check_output(["rustc", "-Vv"], text=True).strip()
    for index in range(args.runs):
        log_path = args.output / f"{args.label}-{index + 1}.log"
        started = time.perf_counter()
        peak_rss = 0
        with log_path.open("w", encoding="utf-8") as log:
            child = subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT)
            while child.poll() is None:
                if psutil:
                    try:
                        root = psutil.Process(child.pid)
                        total = 0
                        for process in [root, *root.children(recursive=True)]:
                            try:
                                total += process.memory_info().rss
                            except (psutil.NoSuchProcess, psutil.AccessDenied):
                                pass
                        peak_rss = max(peak_rss, total)
                    except (psutil.NoSuchProcess, psutil.AccessDenied):
                        pass
                time.sleep(0.1)
        record = {
            "label": args.label, "run": index + 1, "command": command,
            "wall_seconds": round(time.perf_counter() - started, 3),
            "sampled_peak_process_tree_rss_bytes": peak_rss if psutil else None,
            "exit_code": child.returncode, "rustc": rustc,
            "cargo": subprocess.check_output(["cargo", "-V"], text=True).strip(),
            "platform": platform.platform(), "logical_cpus": os.cpu_count(),
            "jobs": args.jobs, "debug": args.debug,
            "cargo_lock_sha256": hashlib.sha256(manifest.with_name("Cargo.lock").read_bytes()).hexdigest(),
            "log": str(log_path.resolve()),
        }
        with (args.output / "build-metrics.jsonl").open("a", encoding="utf-8") as output:
            output.write(json.dumps(record) + "\n")
        print(json.dumps(record), flush=True)
        if child.returncode:
            return child.returncode
    return 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, default=Path(__file__).resolve().parents[1] / "Cargo.toml")
    parser.add_argument("--target-dir", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--label", required=True)
    parser.add_argument("--runs", type=int, default=1)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--debug", type=int, choices=[0, 1, 2], default=0)
    parser.add_argument("--command", choices=["build", "check", "test"], default="build")
    parser.add_argument("cargo_args", nargs=argparse.REMAINDER)
    options = parser.parse_args()
    if options.cargo_args[:1] == ["--"]:
        options.cargo_args = options.cargo_args[1:]
    if options.runs < 1 or options.jobs < 1:
        parser.error("runs and jobs must be positive")
    if not options.label or Path(options.label).name != options.label or any(c in options.label for c in '/\\:'):
        parser.error("label must be a simple file name")
    raise SystemExit(run(options))
