#!/usr/bin/env python3
"""Checks the module lists that .gitattributes merges with `merge=union`.

A union merge keeps the lines of both branches without reporting a conflict,
so such a file may only hold lines that survive that: one declaration per line,
sorted and unique, followed by fixed `use` lines.
"""

import re
import sys
from pathlib import Path

DECLARATION = re.compile(r"^(?:pub(?:\([a-z]+\))? )?mod ([a-z0-9_]+);$")
FIXED_USES = ("use actor::*;", "pub use exports::*;")


def union_files(attributes: str) -> list[str]:
    files = []
    for line in attributes.splitlines():
        parts = line.split()
        if parts and not parts[0].startswith("#") and "merge=union" in parts[1:]:
            files.append(parts[0])
    return files


def problems(source: str) -> list[str]:
    found = []
    previous = ""
    uses = set()
    for number, line in enumerate(source.splitlines(), 1):
        if not line or line.startswith("//"):
            continue
        declaration = DECLARATION.match(line)
        if declaration:
            name = declaration.group(1)
            if name == previous:
                found.append(f"line {number}: `{name}` is declared twice")
            elif name < previous:
                found.append(f"line {number}: `{name}` belongs before `{previous}`")
            previous = max(previous, name)
        elif line in FIXED_USES and line not in uses:
            uses.add(line)
        else:
            found.append(f"line {number}: only `mod name;` lines belong here: {line}")
    return found


def check(root: Path) -> list[str]:
    attributes = (root / ".gitattributes").read_text(encoding="utf-8")
    files = union_files(attributes)
    if not files:
        return [".gitattributes: no file uses merge=union"]
    found = []
    for file in files:
        path = root / file
        if not path.is_file():
            found.append(f"{file}: listed in .gitattributes but missing")
            continue
        source = path.read_text(encoding="utf-8")
        found.extend(f"{file}: {problem}" for problem in problems(source))
    return found


def main() -> int:
    found = check(Path(__file__).resolve().parents[2])
    for problem in found:
        print(problem, file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
