"""Reproduce tracked-source counts without compiling or executing project tests."""

from __future__ import annotations

import argparse
import bisect
import json
import re
import subprocess
from collections import defaultdict
from pathlib import Path

ROOT = next(parent for parent in Path(__file__).resolve().parents if (parent / ".trellis").is_dir())
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--include-untracked", action="store_true",
                    help="Include new, nonignored files when reviewing an uncommitted extraction")
parser.add_argument("--output", type=Path,
                    default=Path(__file__).with_name("source_inventory_current.json"))
options = parser.parse_args()
OUT = options.output
git_args = ["git", "ls-files", "-z"]
if options.include_untracked:
    git_args.extend(["--cached", "--others", "--exclude-standard"])
TRACKED = sorted(set(subprocess.check_output(git_args, cwd=ROOT).decode("utf-8").split("\0")))
EXTENSIONS = {".rs", ".py", ".ts", ".tsx", ".js", ".jsx", ".css", ".mjs"}


def mask_literals(text: str) -> str:
    """Preserve offsets/newlines while hiding Rust comments and string braces.

    This is a lexical estimate, not a Rust AST or expanded cfg analysis. It
    handles nested block comments, raw/normal strings, and character literals.
    """
    chars = list(text)
    i = 0
    while i < len(text):
        end = i
        if text.startswith("//", i):
            end = text.find("\n", i)
            end = len(text) if end < 0 else end
        elif text.startswith("/*", i):
            depth, end = 1, i + 2
            while end < len(text) and depth:
                if text.startswith("/*", end):
                    depth, end = depth + 1, end + 2
                elif text.startswith("*/", end):
                    depth, end = depth - 1, end + 2
                else:
                    end += 1
        else:
            raw = re.match(r'(?:br|cr|r)(#*)"', text[i:]) if text[i] in "brc" else None
            if raw:
                delimiter = '"' + raw.group(1)
                stop = text.find(delimiter, i + raw.end())
                end = len(text) if stop < 0 else stop + len(delimiter)
            elif text[i] == '"':
                end = i + 1
                while end < len(text):
                    if text[end] == "\\":
                        end += 2
                    elif text[end] == '"':
                        end += 1
                        break
                    else:
                        end += 1
            elif text[i] == "'":
                char = re.match(r"'(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.)|[^'\\\n])'", text[i:])
                end = i + char.end() if char else i
        if end > i:
            for pos in range(i, min(end, len(text))):
                if chars[pos] not in "\r\n":
                    chars[pos] = " "
            i = end
        else:
            i += 1
    return "".join(chars)


def item_end(mask: str, start: int) -> int:
    # cfg(test) can gate a comma-terminated struct field as well as an item.
    # Track field generics so Arc<Mutex<Vec<(String, String)>>> stays one field.
    field = bool(re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?\w+\s*:(?!:)", mask[start:]))
    parens = brackets = angles = 0
    for pos in range(start, len(mask)):
        ch = mask[pos]
        parens += (ch == "(") - (ch == ")")
        brackets += (ch == "[") - (ch == "]")
        if field:
            angles += (ch == "<") - (ch == ">")
            if ch == "," and not (parens or brackets or angles):
                return pos + 1
        if parens or brackets:
            continue
        if ch == ";":
            return pos + 1
        if ch == "{":
            depth = 1
            for close in range(pos + 1, len(mask)):
                depth += (mask[close] == "{") - (mask[close] == "}")
                if depth == 0:
                    return close + 1
            return len(mask)
    return len(mask)


rows = []
rust = {}
for name in TRACKED:
    path = Path(name)
    if path.suffix not in EXTENSIONS or not name.startswith(("backend-rs/", "backend/", "frontend/")):
        continue
    if not (ROOT / path).is_file():
        # An unstaged move/delete remains in the index; inventory working files.
        continue
    text = (ROOT / path).read_text(encoding="utf-8-sig")
    lines = text.splitlines()
    row = {"path": name, "lines": len(lines), "nonempty": sum(bool(line.strip()) for line in lines)}
    rows.append(row)
    if path.suffix == ".rs":
        rust[name] = (text, mask_literals(text), row)

test_files = set()
for name, (_, mask, _) in rust.items():
    for match in re.finditer(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]", mask):
        suffix = mask[match.end():]
        module = re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;", suffix)
        if module:
            path = Path(name)
            base = path.parent if path.stem in {"main", "lib", "mod"} else path.with_suffix("")
            for candidate in [base / (module.group(1) + ".rs"), base / module.group(1) / "mod.rs"]:
                if candidate.as_posix() in rust:
                    test_files.add(candidate.as_posix())

edges = defaultdict(set)
for name, (text, mask, row) in rust.items():
    starts = [0] + [match.end() for match in re.finditer("\n", text)]
    test_lines, contract_lines = set(), set()
    ranges = []
    if name in test_files:
        test_lines.update(range(len(text.splitlines())))
        ranges.append((0, len(mask)))
    for match in re.finditer(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]", mask):
        end = item_end(mask, match.end())
        ranges.append((match.start(), end))
        test_lines.update(range(bisect.bisect_right(starts, match.start()) - 1, bisect.bisect_right(starts, end - 1)))
    contracts = list(re.finditer(r"\bfn\s+(\w*owner_contract)\s*\(", mask))
    for match in contracts:
        end = item_end(mask, match.end() - 1)
        contract_lines.update(range(bisect.bisect_right(starts, match.start()) - 1, bisect.bisect_right(starts, end - 1)))
    lines = text.splitlines()
    row.update(test_nonempty_estimate=sum(bool(line.strip()) for n, line in enumerate(lines) if n in test_lines),
               runtime_nonempty_estimate=sum(bool(line.strip()) for n, line in enumerate(lines) if n not in test_lines),
               owner_contract_functions=len(contracts),
               owner_contract_runtime_nonempty_estimate=sum(bool(line.strip()) for n, line in enumerate(lines) if n in contract_lines and n not in test_lines))
    runtime_mask = list(mask)
    for start, end in ranges:
        runtime_mask[start:end] = " " * (end - start)
    module = name.split("/")[3].removesuffix(".rs") if name.startswith("backend-rs/src/services/") else None
    if module and module != "mod":
        edges[module].update(re.findall(r"crate::services::(\w+)", "".join(runtime_mask)))
        edges[module].discard(module)


def aggregate(items):
    fields = ["lines", "nonempty", "test_nonempty_estimate", "runtime_nonempty_estimate", "owner_contract_functions", "owner_contract_runtime_nonempty_estimate"]
    return {"files": len(items), **{field: sum(row.get(field, 0) for row in items) for field in fields}}


groups = defaultdict(list)
for row in rows:
    parts = row["path"].split("/")
    group = "/".join(parts[:3]) if parts[0] == "backend-rs" and len(parts) > 3 else "/".join(parts[:2])
    groups[group].append(row)

result = {"method": f"git ls-files {'tracked and nonignored untracked' if options.include_untracked else 'tracked'} source; physical/nonempty include comments and string data; cfg(test) lexical estimates only",
          "groups": {name: aggregate(items) for name, items in sorted(groups.items())},
          "rust_total": aggregate([row for row in rows if row["path"].endswith(".rs")]),
          "frontend_total": aggregate([row for row in rows if row["path"].startswith("frontend/")]),
          "python_total": aggregate([row for row in rows if row["path"].endswith(".py")]),
          "test_only_rust_files": sorted(test_files),
          "largest_rust_runtime_estimate": sorted((row for row in rows if row["path"].endswith(".rs")), key=lambda row: row["runtime_nonempty_estimate"], reverse=True)[:20],
          "largest_frontend": sorted((row for row in rows if row["path"].startswith("frontend/src/")), key=lambda row: row["lines"], reverse=True)[:10],
          "service_explicit_outgoing_edges": {name: sorted(targets) for name, targets in sorted(edges.items())},
          "files": rows}
OUT.write_text(json.dumps(result, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
print(json.dumps({key: value for key, value in result.items() if key not in {"files", "service_explicit_outgoing_edges", "test_only_rust_files"}}, ensure_ascii=False, indent=2))
