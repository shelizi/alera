"""Print the GPUI tests that a plain `cargo test` leaves out, and why.

Reads the sources, so it also names the tests that an opt-in feature gates,
which the test binaries of the default features do not even contain.
"""

import os
import pathlib
import re

ROOT = pathlib.Path(__file__).resolve().parent.parent
IGNORED = re.compile(
    r'#\[ignore(?:\s*=\s*"(?P<reason>[^"]*)")?\]'
    r"(?:\s*#\[[^\n]*\])*\s*"
    r"(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(?P<name>\w+)"
)

rows = []
for folder in ("src", "tests"):
    for path in sorted((ROOT / folder).rglob("*.rs")):
        for match in IGNORED.finditer(path.read_text(encoding="utf-8")):
            rows.append(
                f"{path.relative_to(ROOT).as_posix()}: {match['name']} - "
                f"{match['reason'] or 'no reason given'}"
            )

lines = [f"{len(rows)} GPUI tests are marked `#[ignore]`:", ""]
lines += [f"- {row}" for row in rows]
text = "\n".join(lines) + "\n"
print(text)
summary = os.environ.get("GITHUB_STEP_SUMMARY")
if summary:
    with open(summary, "a", encoding="utf-8") as out:
        out.write(text)
