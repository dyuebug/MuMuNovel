"""Measure paired Cargo scenarios in private snapshots without editing application files.

Each cold sample gets a fresh target directory. Downloaded registry packages and
OS file caches are deliberately retained; this is target-cold, not a cold OS.
Run from the repository root while other compiler work is paused.
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
from datetime import datetime, timezone


ROOT = next(parent for parent in Path(__file__).resolve().parents if (parent / ".trellis").is_dir())
RESEARCH = Path(__file__).resolve().parent
WORK = ROOT / ".codex-tmp/architecture-rust-build"
METRIC_SCRIPT = ROOT / "backend-rs/tools/build_metrics.py"


def tree_digest(directory: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted(directory.rglob("*")):
        if path.is_file() and not any(part == "target" for part in path.parts):
            digest.update(path.relative_to(directory).as_posix().encode())
            digest.update(b"\0")
            digest.update(path.read_bytes())
    return digest.hexdigest()


def copy_snapshot(source: Path, destination: Path) -> None:
    destination.mkdir(parents=True)
    for filename in ("Cargo.toml", "Cargo.lock"):
        shutil.copy2(source / filename, destination / filename)
    for dirname in ("src", "crates"):
        if (source / dirname).is_dir():
            shutil.copytree(source / dirname, destination / dirname)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--name", required=True)
    parser.add_argument("--samples", type=int, default=3)
    args = parser.parse_args()
    if not re.fullmatch(r"[a-z0-9-]+", args.name) or args.samples < 3:
        parser.error("name must be lowercase/hyphenated; samples must be at least three")
    run_root = WORK / args.name
    output = RESEARCH / "metrics" / args.name
    output.mkdir(parents=True)
    snapshots = {"baseline": run_root / "baseline", "optimized": run_root / "optimized"}
    copy_snapshot(WORK / "baseline", snapshots["baseline"])
    copy_snapshot(ROOT / "backend-rs", snapshots["optimized"])

    spec = importlib.util.spec_from_file_location("build_metrics", METRIC_SCRIPT)
    metrics = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(metrics)
    os.environ["CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER"] = "rust-lld"

    machine = subprocess.check_output(
        ["powershell", "-NoProfile", "-Command",
         "$c=Get-CimInstance Win32_ComputerSystem; $p=Get-CimInstance Win32_Processor; "
         "[pscustomobject]@{ram_bytes=$c.TotalPhysicalMemory;cpu_name=$p.Name;"
         "physical_cores=$p.NumberOfCores;logical_processors=$p.NumberOfLogicalProcessors} | ConvertTo-Json"],
        text=True,
    )
    environment = {
        "created_at_utc": datetime.now(timezone.utc).isoformat(),
        "machine": json.loads(machine),
        "linker": "rust-lld", "jobs": 4, "debug_information": 0,
        "profile": "dev", "features": "default", "offline": True,
        "rustc": subprocess.check_output(["rustc", "-Vv"], text=True).strip(),
        "cargo": subprocess.check_output(["cargo", "-V"], text=True).strip(),
        "snapshot_sha256": {key: tree_digest(value) for key, value in snapshots.items()},
        "lockfile_sha256": {key: hashlib.sha256((value / "Cargo.lock").read_bytes()).hexdigest()
                            for key, value in snapshots.items()},
        "limits": "Target-cold with warm download/OS caches; uncontrolled background services; serial paired order alternates by sample.",
    }
    (output / "environment.json").write_text(json.dumps(environment, indent=2) + "\n", encoding="utf-8")

    results = []

    def build(variant: str, scenario: str, index: int, target: Path, measured: bool = True) -> int:
        label = f"{variant}-{scenario}-{index}"
        print(f"START {label}", flush=True)
        options = argparse.Namespace(
            manifest=snapshots[variant] / "Cargo.toml", output=output,
            command="build", target_dir=target, label=label, runs=1,
            debug=0, jobs=4, cargo_args=["--offline", "--verbose"],
        )
        code = metrics.run(options)
        record = json.loads((output / "build-metrics.jsonl").read_text(encoding="utf-8").splitlines()[-1])
        log = Path(record["log"]).read_text(encoding="utf-8")
        record.update(variant=variant, scenario=scenario, sample=index, measured=measured,
                      compiled_packages=re.findall(r"^\s*Compiling ([\w-]+) v([^\s]+)", log, re.MULTILINE),
                      fresh_local_contract=bool(re.search(r"Fresh mumu-generation-contract", log)),
                      snapshot_sha256=tree_digest(snapshots[variant]))
        with (output / "scenarios.jsonl").open("a", encoding="utf-8") as file:
            file.write(json.dumps(record) + "\n")
        results.append(record)
        return code

    for index in range(1, args.samples + 1):
        order = ("baseline", "optimized") if index % 2 else ("optimized", "baseline")
        for variant in order:
            target = run_root / f"target-{variant}-{index}"
            if target.exists():
                raise RuntimeError(f"Refusing a nonempty cold target: {target}")
            for scenario in ("cold", "warm"):
                if build(variant, scenario, index, target):
                    return 1

            leaf = snapshots[variant] / "src/db/connection.rs"
            contract = snapshots[variant] / (
                "src/services/generation_contract_service/schema_owner.rs" if variant == "baseline"
                else "crates/generation-contract/src/schema_owner.rs")
            edits = (
                ("leaf-edit", leaf, b'"postgres"', b'concat!("post", "gres")'),
                ("shared-contract-edit", contract, b'"generation-contract/v1"', b'concat!("generation-contract/", "v1")'),
            )
            for scenario, path, old, new in edits:
                original = path.read_bytes()
                if old not in original:
                    raise RuntimeError(f"Missing edit anchor: {path}")
                try:
                    path.write_bytes(original.replace(old, new, 1))
                    if build(variant, scenario, index, target):
                        return 1
                finally:
                    path.write_bytes(original)
                # Restore the original artifacts before measuring the next source edit.
                if scenario == "leaf-edit" and build(variant, "restore-leaf", index, target, False):
                    return 1

    summary = {}
    for variant in snapshots:
        summary[variant] = {}
        for scenario in ("cold", "warm", "leaf-edit", "shared-contract-edit"):
            selected = [r for r in results if r["variant"] == variant and r["scenario"] == scenario]
            seconds = [r["wall_seconds"] for r in selected]
            summary[variant][scenario] = {
                "samples": len(seconds), "median_seconds": statistics.median(seconds),
                "min_seconds": min(seconds), "max_seconds": max(seconds),
                "stdev_seconds": statistics.stdev(seconds),
                "median_peak_rss_bytes": statistics.median(r["sampled_peak_process_tree_rss_bytes"] for r in selected),
                "compiled_packages": [r["compiled_packages"] for r in selected],
                "fresh_local_contract": [r["fresh_local_contract"] for r in selected],
            }
    restoration = {
        key: {"initial_sha256": environment["snapshot_sha256"][key],
              "final_sha256": tree_digest(value)}
        for key, value in snapshots.items()
    }
    if any(item["initial_sha256"] != item["final_sha256"] for item in restoration.values()):
        raise RuntimeError("Snapshot source restoration audit failed")
    (output / "restoration-audit.json").write_text(json.dumps(restoration, indent=2) + "\n", encoding="utf-8")
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    lines = ["# Repeated build scenario results", "", "See environment.json, scenarios.jsonl and individual verbose logs for raw evidence.",
             "All builds select the full default feature set; no tests are compiled or run.", "",
             "| Variant | Scenario | n | Median seconds | Min | Max | Stdev |", "| --- | --- | ---: | ---: | ---: | ---: | ---: |"]
    for variant, scenarios in summary.items():
        for scenario, values in scenarios.items():
            lines.append(f"| {variant} | {scenario} | {values['samples']} | {values['median_seconds']:.3f} | {values['min_seconds']:.3f} | {values['max_seconds']:.3f} | {values['stdev_seconds']:.3f} |")
    lines.extend(["", "Leaf edit changes the database driver's return expression from a literal to equivalent concat!.",
                  "Shared-contract edit changes the public schema-version literal to equivalent concat!.",
                  "Both edits change actual Rust tokens without changing runtime values. Only private copies are changed.",
                  "A restoration build separates leaf and contract scenarios; its time is not included in summary.",
                  "These are target-cold measurements, not cold filesystem/download cache measurements.",
                  "Differences include dependency/feature changes and source organization together; they cannot establish individual attribution."])
    (output / "summary.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(json.dumps({variant: {scenario: values["median_seconds"]
                               for scenario, values in scenarios.items()}
                      for variant, scenarios in summary.items()}, indent=2), flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
