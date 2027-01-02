#!/usr/bin/env python3
"""Checks added or updated third-party packages against a base git ref.

For every added or changed package in Cargo.lock, pubspec.lock, or npm-family
lockfiles (package-lock.json, npm-shrinkwrap.json, bun.lock, yarn.lock,
pnpm-lock.yaml):
  - Fails when the lockfile or direct manifest does not pin an exact version
    (or full 40-char commit SHA for git dependencies).
  - Queries only the official registry for that ecosystem, sending only the
    package name (and version where supported), and fails when the release is
    newer than --min-age-days (default 30).
  - Marks offline, missing, unparseable, or non-official registry lookups as
    unverified (無法確認) and fails; never treats them as passing.
  - Supports tool/quality/dependency_exceptions.json entries that carry a
    reason, expiration date (YYYY-MM-DD), and explicit allowed rule codes.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import urllib.parse
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Callable

from dependency_guard_lockfiles import (
    CRATES_IO_SOURCE,
    NPM_OFFICIAL_HOST,
    PUB_DEV_URL,
    SHA1_HEX_RE,
    LockedPackage,
    ecosystem_for_lockfile,
    is_exact_version,
    is_ignored_path,
    parse_lockfile,
)
from dependency_guard_manifests import (
    ManifestPin,
    collect_cargo_manifest_pins,
    collect_npm_manifest_pins,
    collect_pubspec_manifest_pins,
    collect_single_manifest_pins,
    ecosystem_for_manifest,
)
from dependency_guard_registry import (
    ExceptionEntry,
    RegistryLookupError,
    extract_publish_timestamp,
    fetch_json_official,
    load_exceptions,
    official_registry_url,
    parse_iso_timestamp,
)

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_EXCEPTIONS_PATH = ROOT / "tool" / "quality" / "dependency_exceptions.json"
DEFAULT_MIN_AGE_DAYS = 30


@dataclass(frozen=True)
class Finding:
    status: str  # fail, excepted, pass
    rule: str  # age, unpinned, unverified, ok
    ecosystem: str
    lockfile: str
    name: str
    version: str
    message: str


def _find_exception(
    exceptions: list[ExceptionEntry], pkg: LockedPackage, rule: str
) -> ExceptionEntry | None:
    for entry in exceptions:
        if (
            entry.ecosystem == pkg.ecosystem
            and entry.name == pkg.name
            and entry.version == pkg.version
            and rule in entry.allow
        ):
            return entry
    return None


def _is_official_registry_package(pkg: LockedPackage) -> tuple[bool, str]:
    if pkg.ecosystem == "cargo":
        ok = pkg.source == CRATES_IO_SOURCE
        return (ok, "" if ok else f"non-official Cargo registry source: {pkg.source}")
    if pkg.ecosystem == "pub":
        ok = pkg.source.rstrip("/") == PUB_DEV_URL
        return (ok, "" if ok else f"non-official pub hosted URL: {pkg.source}")
    if pkg.ecosystem == "npm":
        parsed = urllib.parse.urlparse(pkg.source)
        ok = parsed.scheme == "https" and parsed.hostname == NPM_OFFICIAL_HOST
        return (ok, "" if ok else f"non-official npm registry source: {pkg.source}")
    return (False, f"unsupported ecosystem: {pkg.ecosystem}")


def diff_packages(
    base_packages: list[LockedPackage], head_packages: list[LockedPackage]
) -> list[LockedPackage]:
    base_checksums: dict[tuple[str, str, str, str], set[str | None]] = {}
    for pkg in base_packages:
        base_checksums.setdefault(pkg.diff_key, set()).add(pkg.checksum)
    changed: list[LockedPackage] = []
    seen: set[tuple[str, str, str, str, str | None]] = set()
    for pkg in head_packages:
        if not pkg.is_third_party:
            continue
        dedupe_key = (*pkg.diff_key, pkg.checksum)
        if dedupe_key in seen:
            continue
        seen.add(dedupe_key)
        existing = base_checksums.get(pkg.diff_key)
        if existing is None or pkg.checksum not in existing:
            changed.append(pkg)
    return changed


def check_packages(
    changed_packages: list[LockedPackage],
    manifest_pins_by_lockfile: dict[str, dict[str, list[ManifestPin]]],
    exceptions: list[ExceptionEntry],
    now: datetime,
    min_age_days: int = DEFAULT_MIN_AGE_DAYS,
    offline: bool = False,
    fetcher: Callable[[str, str], dict] = fetch_json_official,
) -> list[Finding]:
    findings: list[Finding] = []
    cache: dict[tuple[str, str, str], datetime | RegistryLookupError] = {}

    def record(pkg: LockedPackage, rule: str, message: str) -> None:
        exc = _find_exception(exceptions, pkg, rule)
        if exc is not None:
            findings.append(
                Finding(
                    "excepted", rule, pkg.ecosystem, pkg.lockfile, pkg.name, pkg.version,
                    f"{message} (exception until {exc.expires.isoformat()}: {exc.reason})",
                )
            )
            return
        findings.append(Finding("fail", rule, pkg.ecosystem, pkg.lockfile, pkg.name, pkg.version, message))

    for pkg in changed_packages:
        flagged = False
        pin_issues: list[str] = []
        if pkg.source_kind == "git":
            if not pkg.resolved_ref or not SHA1_HEX_RE.match(pkg.resolved_ref):
                pin_issues.append(f"git dependency is not pinned to a 40-char commit SHA ({pkg.resolved_ref!r})")
        elif pkg.source_kind == "registry":
            if not is_exact_version(pkg.version):
                pin_issues.append(f"lockfile version is not exact: {pkg.version!r}")
            if not pkg.checksum:
                pin_issues.append("lockfile entry is missing checksum/integrity hash")
        elif pkg.source_kind == "url":
            if not pkg.checksum:
                pin_issues.append("direct URL dependency is missing checksum/integrity hash")
        else:
            pin_issues.append(f"unsupported dependency source kind: {pkg.source_kind}")

        for pin in manifest_pins_by_lockfile.get(pkg.lockfile, {}).get(pkg.name, []):
            if not pin.is_exact:
                pin_issues.append(f"{pin.manifest}: {pin.reason}")
        for issue in pin_issues:
            record(pkg, "unpinned", issue)
            flagged = True

        if pkg.source_kind != "registry":
            record(pkg, "unverified", f"無法確認: {pkg.source_kind} source cannot be verified on an official package registry")
            continue
        official_ok, official_reason = _is_official_registry_package(pkg)
        if not official_ok:
            record(pkg, "unverified", f"無法確認: {official_reason}")
            continue

        cache_key = (pkg.ecosystem, pkg.name, pkg.version)
        if cache_key not in cache:
            if offline:
                cache[cache_key] = RegistryLookupError("offline mode enabled")
            else:
                try:
                    host, url = official_registry_url(pkg.ecosystem, pkg.name, pkg.version)
                    payload = fetcher(host, url)
                    cache[cache_key] = extract_publish_timestamp(pkg.ecosystem, pkg.version, payload)
                except RegistryLookupError as error:
                    cache[cache_key] = error

        cached = cache[cache_key]
        if isinstance(cached, RegistryLookupError):
            record(pkg, "unverified", f"無法確認: {cached}")
            continue
        age_days = (now - cached).total_seconds() / 86400.0
        if age_days < 0:
            record(pkg, "age", f"publish date {cached.date().isoformat()} is in the future")
        elif age_days < min_age_days:
            record(pkg, "age", f"published {cached.date().isoformat()} ({age_days:.1f} days ago, requires >= {min_age_days} days)")
        elif not flagged:
            findings.append(
                Finding("pass", "ok", pkg.ecosystem, pkg.lockfile, pkg.name, pkg.version,
                        f"published {cached.date().isoformat()} ({age_days:.1f} days ago)")
            )
    return findings


def _git(repo_root: Path, args: list[str], check: bool = True) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        ["git", *args], cwd=repo_root, capture_output=True, text=True, encoding="utf-8", errors="replace"
    )
    if check and result.returncode != 0:
        raise RuntimeError(f"git {' '.join(args)} failed: {result.stderr.strip()}")
    return result


def _read_git_blob(repo_root: Path, rev: str, rel_path: str) -> str | None:
    result = _git(repo_root, ["show", f"{rev}:{rel_path}"], check=False)
    return result.stdout if result.returncode == 0 else None


def _read_worktree_file(repo_root: Path, rel_path: str) -> str | None:
    path = repo_root / rel_path
    return path.read_text(encoding="utf-8", errors="replace") if path.is_file() else None


def _resolve_base_commit(repo_root: Path, base_ref: str, head_ref: str) -> str:
    verify_target = "HEAD" if head_ref == "WORKTREE" else head_ref
    merge_base = _git(repo_root, ["merge-base", base_ref, verify_target], check=False)
    if merge_base.returncode == 0 and merge_base.stdout.strip():
        return merge_base.stdout.strip()
    return _git(repo_root, ["rev-parse", "--verify", f"{base_ref}^{{commit}}"]).stdout.strip()


def _changed_lockfiles(repo_root: Path, base_commit: str, head_ref: str) -> list[str]:
    diff_args = ["diff", "--name-only", base_commit]
    if head_ref != "WORKTREE":
        diff_args.append(head_ref)
    tracked = _git(repo_root, diff_args).stdout.splitlines()
    untracked = _git(repo_root, ["ls-files", "--others", "--exclude-standard"]).stdout.splitlines() if head_ref == "WORKTREE" else []
    found: list[str] = []
    for raw in [*tracked, *untracked]:
        rel = raw.replace("\\", "/").strip()
        if rel and not is_ignored_path(rel) and ecosystem_for_lockfile(rel) is not None and rel not in found:
            found.append(rel)
    return sorted(found)


def _changed_manifests(repo_root: Path, base_commit: str, head_ref: str) -> list[str]:
    diff_args = ["diff", "--name-only", base_commit]
    if head_ref != "WORKTREE":
        diff_args.append(head_ref)
    tracked = _git(repo_root, diff_args).stdout.splitlines()
    untracked = _git(repo_root, ["ls-files", "--others", "--exclude-standard"]).stdout.splitlines() if head_ref == "WORKTREE" else []
    found: list[str] = []
    for raw in [*tracked, *untracked]:
        rel = raw.replace("\\", "/").strip()
        if rel and not is_ignored_path(rel) and ecosystem_for_manifest(rel) is not None and rel not in found:
            found.append(rel)
    return sorted(found)


def _check_changed_manifests(
    manifests: list[str],
    read_base: Callable[[str], str | None],
    read_head: Callable[[str], str | None],
    exceptions: list[ExceptionEntry],
    existing_findings: list[Finding],
) -> list[Finding]:
    seen_unpinned = {
        (f.ecosystem, f.name, f.message)
        for f in existing_findings
        if f.rule == "unpinned"
    }
    findings: list[Finding] = []
    for manifest in manifests:
        ecosystem = ecosystem_for_manifest(manifest)
        if ecosystem is None:
            continue
        head_text = read_head(manifest)
        if head_text is None:
            continue
        base_text = read_base(manifest)
        try:
            head_pins = collect_single_manifest_pins(manifest, ecosystem, head_text)
            base_pins = collect_single_manifest_pins(manifest, ecosystem, base_text) if base_text is not None else {}
        except (ValueError, json.JSONDecodeError) as error:
            findings.append(Finding("fail", "unverified", ecosystem, manifest, manifest, "", f"無法確認: failed to parse manifest: {error}"))
            continue
        base_pairs = {
            (pin.name, pin.raw_spec)
            for pin_list in base_pins.values()
            for pin in pin_list
        }
        for pin_list in head_pins.values():
            for pin in pin_list:
                if (pin.name, pin.raw_spec) in base_pairs or pin.is_exact:
                    continue
                message = f"{pin.manifest}: {pin.reason}"
                if (ecosystem, pin.name, message) in seen_unpinned:
                    continue
                seen_unpinned.add((ecosystem, pin.name, message))
                exc = next(
                    (
                        entry
                        for entry in exceptions
                        if entry.ecosystem == ecosystem
                        and entry.name == pin.name
                        and entry.version == pin.raw_spec
                        and "unpinned" in entry.allow
                    ),
                    None,
                )
                if exc is not None:
                    findings.append(
                        Finding(
                            "excepted",
                            "unpinned",
                            ecosystem,
                            manifest,
                            pin.name,
                            pin.raw_spec,
                            f"{message} (exception until {exc.expires.isoformat()}: {exc.reason})",
                        )
                    )
                else:
                    findings.append(Finding("fail", "unpinned", ecosystem, manifest, pin.name, pin.raw_spec, message))
    return findings


def _collect_manifest_pins(lockfile: str, ecosystem: str, reader: Callable[[str], str | None]) -> dict[str, list[ManifestPin]]:
    if ecosystem == "cargo":
        return collect_cargo_manifest_pins(lockfile, reader)
    if ecosystem == "pub":
        return collect_pubspec_manifest_pins(lockfile, reader)
    if ecosystem == "npm":
        return collect_npm_manifest_pins(lockfile, reader)
    return {}


def run_guard(
    repo_root: Path,
    base_ref: str,
    head_ref: str = "WORKTREE",
    exceptions_path: Path = DEFAULT_EXCEPTIONS_PATH,
    min_age_days: int = DEFAULT_MIN_AGE_DAYS,
    now: datetime | None = None,
    offline: bool = False,
    fetcher: Callable[[str, str], dict] = fetch_json_official,
) -> tuple[int, list[Finding], list[str]]:
    current_time = (now or datetime.now(timezone.utc)).astimezone(timezone.utc)
    exceptions, errors = load_exceptions(exceptions_path, current_time.date())
    if errors:
        return (1, [], errors)
    try:
        base_commit = _resolve_base_commit(repo_root, base_ref, head_ref)
        lockfiles = _changed_lockfiles(repo_root, base_commit, head_ref)
        manifests = _changed_manifests(repo_root, base_commit, head_ref)
    except RuntimeError as error:
        return (1, [], [str(error)])

    read_head = (lambda rel: _read_worktree_file(repo_root, rel)) if head_ref == "WORKTREE" else (lambda rel: _read_git_blob(repo_root, head_ref, rel))
    findings: list[Finding] = []
    changed_packages: list[LockedPackage] = []
    manifest_pins: dict[str, dict[str, list[ManifestPin]]] = {}

    for lockfile in lockfiles:
        ecosystem = ecosystem_for_lockfile(lockfile)
        if ecosystem is None:
            continue
        head_text = read_head(lockfile)
        if head_text is None:
            continue
        if lockfile.endswith("bun.lockb"):
            findings.append(
                Finding("fail", "unverified", "npm", lockfile, lockfile, "",
                        "無法確認: binary bun.lockb cannot be audited; migrate to text bun.lock")
            )
            continue
        base_text = _read_git_blob(repo_root, base_commit, lockfile)
        try:
            head_pkgs = parse_lockfile(lockfile, head_text)
            base_pkgs = parse_lockfile(lockfile, base_text) if base_text is not None else []
        except (ValueError, json.JSONDecodeError) as error:
            findings.append(Finding("fail", "unverified", ecosystem, lockfile, lockfile, "", f"無法確認: failed to parse lockfile: {error}"))
            continue
        diffed = diff_packages(base_pkgs, head_pkgs)
        if not diffed:
            continue
        changed_packages.extend(diffed)
        try:
            manifest_pins[lockfile] = _collect_manifest_pins(lockfile, ecosystem, read_head)
        except (ValueError, json.JSONDecodeError) as error:
            findings.append(Finding("fail", "unverified", ecosystem, lockfile, lockfile, "", f"無法確認: failed to parse manifest for {lockfile}: {error}"))

    findings.extend(check_packages(changed_packages, manifest_pins, exceptions, current_time, min_age_days, offline, fetcher))
    findings.extend(
        _check_changed_manifests(
            manifests,
            lambda rel: _read_git_blob(repo_root, base_commit, rel),
            read_head,
            exceptions,
            findings,
        )
    )
    return (1 if any(f.status == "fail" for f in findings) else 0, findings, [])


def _default_base_ref() -> str:
    if os.environ.get("GITHUB_BASE_REF"):
        return f"origin/{os.environ['GITHUB_BASE_REF']}"
    return os.environ.get("ALERA_BASE_REF") or "main"


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Audit added/changed third-party dependencies.")
    parser.add_argument("--repo-root", type=Path, default=ROOT)
    parser.add_argument("--base", default=_default_base_ref())
    parser.add_argument("--head", default="WORKTREE")
    parser.add_argument("--exceptions", type=Path, default=DEFAULT_EXCEPTIONS_PATH)
    parser.add_argument("--min-age-days", type=int, default=DEFAULT_MIN_AGE_DAYS)
    parser.add_argument("--now", help="Override current UTC date/time (ISO-8601).")
    parser.add_argument("--offline", action="store_true", help="Do not query official registries.")
    args = parser.parse_args(argv)

    now = parse_iso_timestamp(args.now) if args.now else datetime.now(timezone.utc)
    code, findings, errors = run_guard(args.repo_root.resolve(), args.base, args.head, args.exceptions, args.min_age_days, now, args.offline)
    for error in errors:
        print(f"ERROR: {error}", file=sys.stderr)
    for finding in findings:
        tag = {"fail": f"FAIL [{finding.rule}]", "excepted": f"PASS [exception:{finding.rule}]", "pass": "PASS"}[finding.status]
        label = f"{finding.name}@{finding.version}" if finding.version else finding.name
        print(f"{tag} {finding.ecosystem} {label} ({finding.lockfile}): {finding.message}", file=sys.stderr if finding.status == "fail" else sys.stdout)

    fails = sum(1 for f in findings if f.status == "fail")
    unpinned = sum(1 for f in findings if f.status == "fail" and f.rule == "unpinned")
    age = sum(1 for f in findings if f.status == "fail" and f.rule == "age")
    unverified = sum(1 for f in findings if f.status == "fail" and f.rule == "unverified")
    excepted = sum(1 for f in findings if f.status == "excepted")
    passed = sum(1 for f in findings if f.status == "pass")
    print(f"Dependency guard summary: base={args.base} head={args.head} passed={passed} excepted={excepted} failed={fails} (unpinned={unpinned}, age={age}, unverified={unverified})")
    return code


if __name__ == "__main__":
    sys.exit(main())
