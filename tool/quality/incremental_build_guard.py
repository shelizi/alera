#!/usr/bin/env python3
"""Checks that debug and test Cargo incremental compilation stays enabled.

Inspects:
  - Tracked Cargo.toml files (profile.dev, profile.test, and custom profiles
    inheriting from dev/test).
  - Tracked and local .cargo/config(.toml) files (build.incremental,
    profile.dev/test.incremental, env overrides, and rustflags).
  - Project, local development, and CI scripts for CARGO_INCREMENTAL=0/false,
    CARGO_PROFILE_DEV/TEST_INCREMENTAL=0/false, inline `incremental = false`,
    `-C incremental=no|false|0`, or `--no-incremental`.

Release profiles and explicitly documented entries in
tool/quality/incremental_build_exceptions.json (such as CI sccache) are allowed.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
import tomllib
from dataclasses import dataclass
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_EXCEPTIONS_PATH = ROOT / "tool" / "quality" / "incremental_build_exceptions.json"
VALID_KINDS = frozenset({"ci", "release", "local-migration", "test-fixture", "benchmark"})
IGNORED_PREFIXES = ("reference_projects/", ".coding-tools-format/")
SELF_FILES = frozenset(
    {
        "tool/quality/incremental_build_guard.py",
        "tool/quality/incremental_build_exceptions.json",
        "tool/quality/test_incremental_build_guard.py",
    }
)
SCRIPT_ROOTS = (
    ".github/",
    "tool/",
    "scripts/",
    "lib/",
    "packages/",
    "rust/",
    "rust_builder/",
    "desktop_gpui/",
    "cloud/",
    "native_preview/",
    "mobile/",
)
SCRIPT_SUFFIXES = frozenset(
    {
        ".sh",
        ".bash",
        ".ps1",
        ".psm1",
        ".bat",
        ".cmd",
        ".yml",
        ".yaml",
        ".py",
        ".dart",
        ".mjs",
        ".js",
        ".ts",
        ".cmake",
        ".gradle",
        ".kts",
    }
)
CARGO_CONFIG_NAMES = frozenset({"config", "config.toml"})

SCRIPT_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    (
        "CARGO_INCREMENTAL disabled",
        re.compile(
            r"""\bCARGO_INCREMENTAL\b["']?\s*(?:\]\s*=|=|:|,)\s*["']?(?:0|false)\b""",
            re.IGNORECASE,
        ),
    ),
    (
        "CARGO_PROFILE_DEV_INCREMENTAL disabled",
        re.compile(
            r"""\bCARGO_PROFILE_DEV_INCREMENTAL\b["']?\s*(?:\]\s*=|=|:|,)\s*["']?(?:0|false)\b""",
            re.IGNORECASE,
        ),
    ),
    (
        "CARGO_PROFILE_TEST_INCREMENTAL disabled",
        re.compile(
            r"""\bCARGO_PROFILE_TEST_INCREMENTAL\b["']?\s*(?:\]\s*=|=|:|,)\s*["']?(?:0|false)\b""",
            re.IGNORECASE,
        ),
    ),
    (
        "inline incremental = false",
        re.compile(r"""(?:(?<![A-Za-z0-9_])|[`\\][nr])incremental\s*=\s*["']?(?:false|0)\b""", re.IGNORECASE),
    ),
    (
        "rustc -C incremental disabled",
        re.compile(r"""-C\s*incremental=(?:no|false|0)\b""", re.IGNORECASE),
    ),
    (
        "--no-incremental flag",
        re.compile(r"""--no-incremental\b""", re.IGNORECASE),
    ),
)

_RUSTFLAG_DISABLE_RE = re.compile(r"""^incremental=(?:no|false|0)$""", re.IGNORECASE)


@dataclass(frozen=True)
class ExceptionEntry:
    path: str
    kind: str
    pattern: str
    reason: str
    max_matches: int = 1


@dataclass(frozen=True)
class Violation:
    path: str
    line: int
    reason: str
    snippet: str


def _is_falsy_setting(value: object) -> bool:
    if isinstance(value, bool):
        return not value
    if isinstance(value, int):
        return value == 0
    if isinstance(value, str):
        return value.strip().lower() in ("0", "false", "no")
    return False


def _is_ignored(rel_path: str) -> bool:
    normalized = rel_path.replace("\\", "/")
    return normalized in SELF_FILES or any(normalized.startswith(p) for p in IGNORED_PREFIXES)


def _is_cargo_config(rel_path: str) -> bool:
    pure = PurePosixPath(rel_path.replace("\\", "/"))
    return pure.name in CARGO_CONFIG_NAMES and pure.parent.name in (".cargo", "cargo")


def _is_script_file(rel_path: str) -> bool:
    normalized = rel_path.replace("\\", "/")
    pure = PurePosixPath(normalized)
    lower_name = pure.name.lower()
    if pure.name in ("Makefile", "makefile") or pure.name.startswith("Makefile."):
        return True
    if lower_name == "cmakelists.txt":
        return True
    in_root = pure.parent == PurePosixPath(".")
    if not in_root and not any(normalized.startswith(root) for root in SCRIPT_ROOTS):
        return False
    return pure.suffix.lower() in SCRIPT_SUFFIXES


def _is_comment_line(rel_path: str, line: str) -> bool:
    stripped = line.lstrip()
    if not stripped:
        return True
    suffix = PurePosixPath(rel_path).suffix.lower()
    if suffix in (".bat", ".cmd"):
        return stripped.startswith("::") or stripped.lower().startswith("rem ")
    if suffix in (".dart", ".js", ".mjs", ".ts"):
        return stripped.startswith(("//", "/*", "*"))
    return stripped.startswith("#")


def load_exceptions(path: Path) -> tuple[list[ExceptionEntry], list[str]]:
    if not path.exists():
        return ([], [f"Exceptions file is missing: {path}"])
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        return ([], [f"Failed to read exceptions file {path}: {error}"])
    if not isinstance(data, dict) or not isinstance(data.get("exceptions"), list):
        return ([], [f"Exceptions file {path} must contain an object with an `exceptions` list"])

    entries: list[ExceptionEntry] = []
    errors: list[str] = []
    for index, raw in enumerate(data["exceptions"], 1):
        label = f"{path}: exception #{index}"
        if not isinstance(raw, dict):
            errors.append(f"{label} must be an object")
            continue
        entry_path = str(raw.get("path", "")).replace("\\", "/").strip()
        kind = str(raw.get("kind", "")).strip()
        pattern = str(raw.get("pattern", "")).strip()
        reason = str(raw.get("reason", "")).strip()
        max_matches = raw.get("max_matches", 1)
        if not entry_path or not pattern or not reason:
            errors.append(f"{label}: `path`, `pattern`, and `reason` are required")
            continue
        if kind not in VALID_KINDS:
            errors.append(f"{label}: invalid kind {kind!r} (expected one of {sorted(VALID_KINDS)})")
            continue
        if not isinstance(max_matches, int) or isinstance(max_matches, bool) or max_matches < 1:
            errors.append(f"{label}: `max_matches` must be a positive integer")
            continue
        entries.append(ExceptionEntry(entry_path, kind, pattern, reason, max_matches))
    return (entries, errors)


def _check_rustflags(rel_path: str, flags: object, label: str) -> list[Violation]:
    violations: list[Violation] = []
    if isinstance(flags, str):
        tokens = flags.split()
    elif isinstance(flags, list):
        tokens = [str(item) for item in flags]
    else:
        return violations
    for idx, token in enumerate(tokens):
        compact = token.strip()
        if re.match(r"^-C\s*incremental=(?:no|false|0)$", compact, re.IGNORECASE):
            violations.append(Violation(rel_path, 0, f"{label} disables incremental compilation", compact))
        elif compact == "-C" and idx + 1 < len(tokens) and _RUSTFLAG_DISABLE_RE.match(tokens[idx + 1].strip()):
            violations.append(
                Violation(rel_path, 0, f"{label} disables incremental compilation", f"-C {tokens[idx + 1]}")
            )
    return violations


def _check_profiles(rel_path: str, profiles: dict) -> list[Violation]:
    violations: list[Violation] = []
    checked = {"dev", "test"}
    for name, table in profiles.items():
        if isinstance(table, dict) and str(table.get("inherits", "")).strip() in ("dev", "test"):
            checked.add(name)
    for name in sorted(checked):
        table = profiles.get(name)
        if not isinstance(table, dict):
            continue
        if "incremental" in table and _is_falsy_setting(table["incremental"]):
            violations.append(
                Violation(rel_path, 0, f"[profile.{name}] sets incremental = {table['incremental']!r}", f"incremental = {table['incremental']!r}")
            )
        pkg_overrides = table.get("package")
        if isinstance(pkg_overrides, dict):
            for pkg_name, pkg_table in pkg_overrides.items():
                if isinstance(pkg_table, dict) and "incremental" in pkg_table and _is_falsy_setting(pkg_table["incremental"]):
                    violations.append(
                        Violation(
                            rel_path,
                            0,
                            f"[profile.{name}.package.{pkg_name}] sets incremental = {pkg_table['incremental']!r}",
                            f"incremental = {pkg_table['incremental']!r}",
                        )
                    )
    return violations


def scan_cargo_toml(rel_path: str, text: str) -> list[Violation]:
    try:
        data = tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        return [Violation(rel_path, 0, f"failed to parse Cargo.toml: {error}", "")]
    profiles = data.get("profile")
    return _check_profiles(rel_path, profiles) if isinstance(profiles, dict) else []


def scan_cargo_config(rel_path: str, text: str) -> list[Violation]:
    try:
        data = tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        return [Violation(rel_path, 0, f"failed to parse Cargo config: {error}", "")]
    violations: list[Violation] = []
    build = data.get("build")
    if isinstance(build, dict):
        if "incremental" in build and _is_falsy_setting(build["incremental"]):
            violations.append(
                Violation(rel_path, 0, f"[build] sets incremental = {build['incremental']!r}", f"incremental = {build['incremental']!r}")
            )
        violations.extend(_check_rustflags(rel_path, build.get("rustflags"), "[build].rustflags"))
    targets = data.get("target")
    if isinstance(targets, dict):
        for target_name, table in targets.items():
            if isinstance(table, dict):
                violations.extend(_check_rustflags(rel_path, table.get("rustflags"), f"[target.{target_name}].rustflags"))
    profiles = data.get("profile")
    if isinstance(profiles, dict):
        violations.extend(_check_profiles(rel_path, profiles))
    env_table = data.get("env")
    if isinstance(env_table, dict):
        for key in ("CARGO_INCREMENTAL", "CARGO_PROFILE_DEV_INCREMENTAL", "CARGO_PROFILE_TEST_INCREMENTAL"):
            if key not in env_table:
                continue
            raw = env_table[key]
            value = raw.get("value") if isinstance(raw, dict) else raw
            if _is_falsy_setting(value):
                violations.append(Violation(rel_path, 0, f"[env] sets {key} = {value!r}", f"{key} = {value!r}"))
    return violations


def scan_script_text(rel_path: str, text: str) -> list[Violation]:
    violations: list[Violation] = []
    for line_no, raw_line in enumerate(text.splitlines(), 1):
        if _is_comment_line(rel_path, raw_line):
            continue
        for reason, pattern in SCRIPT_PATTERNS:
            if pattern.search(raw_line):
                violations.append(Violation(rel_path, line_no, reason, raw_line.strip()))
                break
    return violations


def _list_repo_files(repo_root: Path) -> list[str]:
    result = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=repo_root,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if result.returncode == 0:
        files = [line.replace("\\", "/").strip() for line in result.stdout.splitlines() if line.strip()]
    else:
        files = [
            path.relative_to(repo_root).as_posix()
            for path in repo_root.rglob("*")
            if path.is_file() and ".git" not in path.parts
        ]
    # Also inspect local git-ignored .cargo/config(.toml) files if present.
    for candidate in (".cargo/config.toml", ".cargo/config", "rust/.cargo/config.toml", "rust/.cargo/config"):
        if (repo_root / candidate).is_file() and candidate not in files:
            files.append(candidate)
    return sorted(dict.fromkeys(files))


def check_repo(
    repo_root: Path,
    exceptions_path: Path = DEFAULT_EXCEPTIONS_PATH,
    check_env: bool = False,
    env: dict[str, str] | None = None,
) -> tuple[int, list[Violation], list[str], list[str]]:
    exceptions, errors = load_exceptions(exceptions_path)
    if errors:
        return (1, [], [], errors)

    raw_violations: list[Violation] = []
    for rel_path in _list_repo_files(repo_root):
        if _is_ignored(rel_path):
            continue
        full_path = repo_root / rel_path
        if not full_path.is_file():
            continue
        if PurePosixPath(rel_path).name == "Cargo.toml":
            raw_violations.extend(scan_cargo_toml(rel_path, full_path.read_text(encoding="utf-8", errors="replace")))
        elif _is_cargo_config(rel_path):
            raw_violations.extend(scan_cargo_config(rel_path, full_path.read_text(encoding="utf-8", errors="replace")))
        elif _is_script_file(rel_path):
            raw_violations.extend(scan_script_text(rel_path, full_path.read_text(encoding="utf-8", errors="replace")))

    if check_env:
        active_env = os.environ if env is None else env
        for key in ("CARGO_INCREMENTAL", "CARGO_PROFILE_DEV_INCREMENTAL", "CARGO_PROFILE_TEST_INCREMENTAL"):
            if key in active_env and _is_falsy_setting(active_env[key]):
                raw_violations.append(
                    Violation("<env>", 0, f"environment sets {key}={active_env[key]!r}", f"{key}={active_env[key]}")
                )

    match_counts = [0] * len(exceptions)
    failures: list[Violation] = []
    excepted: list[str] = []
    for violation in raw_violations:
        matched_index: int | None = None
        for idx, exc in enumerate(exceptions):
            if exc.path == violation.path and exc.pattern in violation.snippet:
                matched_index = idx
                break
        if matched_index is None:
            failures.append(violation)
            continue
        match_counts[matched_index] += 1
        exc = exceptions[matched_index]
        if match_counts[matched_index] > exc.max_matches:
            failures.append(
                Violation(
                    violation.path,
                    violation.line,
                    f"{violation.reason} (exceeds max_matches={exc.max_matches} for exception)",
                    violation.snippet,
                )
            )
        else:
            excepted.append(f"{violation.path}:{violation.line} [{exc.kind}] {exc.reason}")

    stale_errors = [
        f"Stale exception in {exceptions_path}: {exc.path!r} pattern {exc.pattern!r} matched 0 times"
        for exc, count in zip(exceptions, match_counts)
        if count == 0
    ]
    all_errors = [*errors, *stale_errors]
    return (1 if (failures or all_errors) else 0, failures, excepted, all_errors)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Ensure debug/test Cargo incremental compilation stays enabled.")
    parser.add_argument("--repo-root", type=Path, default=ROOT)
    parser.add_argument("--exceptions", type=Path, default=DEFAULT_EXCEPTIONS_PATH)
    parser.add_argument("--check-env", action="store_true", help="Also fail if current env disables incremental builds.")
    args = parser.parse_args(argv)

    code, failures, excepted, errors = check_repo(args.repo_root.resolve(), args.exceptions, args.check_env)
    for error in errors:
        print(f"ERROR: {error}", file=sys.stderr)
    for item in excepted:
        print(f"PASS [exception] {item}")
    for failure in failures:
        loc = f"{failure.path}:{failure.line}" if failure.line else failure.path
        print(f"FAIL {loc}: {failure.reason}: {failure.snippet}", file=sys.stderr)
    print(f"Incremental build guard summary: excepted={len(excepted)} failed={len(failures)} errors={len(errors)}")
    return code


if __name__ == "__main__":
    sys.exit(main())
