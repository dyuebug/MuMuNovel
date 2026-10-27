"""Compare active package/version sets; this does not measure compilation cost."""

from __future__ import annotations

import json
from pathlib import Path
import re
import subprocess

ROOT = next(parent for parent in Path(__file__).resolve().parents if (parent / ".trellis").is_dir())
OUTPUT = Path(__file__).with_name("dependency_inventory_after.json")
configurations = {
    "default": [],
    "postgres": ["--no-default-features", "--features", "postgres"],
    "sqlite": ["--no-default-features", "--features", "sqlite"],
    "postgres-mcp-http": ["--no-default-features", "--features", "postgres,mcp-http"],
    "postgres-mcp-stdio": ["--no-default-features", "--features", "postgres,mcp-stdio"],
}
result = {}
for name, feature_args in configurations.items():
    command = [
        "cargo", "tree", "--offline", "--locked", "--manifest-path", "backend-rs/Cargo.toml",
        "--target", "x86_64-unknown-linux-gnu", "--edges", "normal,build",
        "--prefix", "none", "--no-dedupe", *feature_args,
    ]
    output = subprocess.check_output(command, cwd=ROOT, text=True, encoding="utf-8")
    packages = sorted(set(re.findall(r"^([\w-]+) v([^\s]+)", output, re.MULTILINE)))
    result[name] = {
        "command": command,
        "resolved_package_version_pairs_including_workspace_packages": len(packages),
        "packages": packages,
    }
OUTPUT.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(json.dumps({name: entry["resolved_package_version_pairs_including_workspace_packages"]
                  for name, entry in result.items()}, indent=2))
