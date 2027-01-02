"""Manifest exact-pin checks for tool/quality/dependency_guard.py."""

from __future__ import annotations

import json
import tomllib
from dataclasses import dataclass
from pathlib import PurePosixPath
from typing import Callable

from dependency_guard_lockfiles import (
    SHA1_HEX_RE,
    git_sha_from_url,
    is_exact_version,
    split_name_and_spec,
    unquote,
)


@dataclass(frozen=True)
class ManifestPin:
    manifest: str
    name: str
    raw_spec: str
    is_exact: bool
    reason: str = ""


def _check_cargo_dep_spec(manifest: str, name: str, spec: object) -> ManifestPin | None:
    if isinstance(spec, str):
        version = spec.strip()
        if version.startswith("=") and is_exact_version(version[1:]):
            return ManifestPin(manifest, name, version, True)
        return ManifestPin(
            manifest,
            name,
            version,
            False,
            f"Cargo dependency version must use exact `=<version>`, got {version!r}",
        )
    if not isinstance(spec, dict):
        return None
    if spec.get("workspace") or "path" in spec:
        return None
    if "git" in spec:
        rev = str(spec.get("rev", "")).strip()
        if "branch" in spec or "tag" in spec or not SHA1_HEX_RE.match(rev):
            return ManifestPin(
                manifest,
                name,
                str(spec.get("git")),
                False,
                "Cargo git dependency must pin a 40-char commit `rev` without branch/tag",
            )
        return ManifestPin(manifest, name, f"git#{rev}", True)
    version = str(spec.get("version", "")).strip()
    if version.startswith("=") and is_exact_version(version[1:]):
        return ManifestPin(manifest, name, version, True)
    return ManifestPin(
        manifest,
        name,
        version,
        False,
        f"Cargo dependency version must use exact `=<version>`, got {version!r}",
    )


def collect_cargo_manifest_pins(
    lockfile: str,
    read_file: Callable[[str], str | None],
) -> dict[str, list[ManifestPin]]:
    pins: dict[str, list[ManifestPin]] = {}
    root_dir = PurePosixPath(lockfile.replace("\\", "/")).parent
    prefix = "" if str(root_dir) == "." else f"{root_dir}/"
    root_manifest = f"{prefix}Cargo.toml"
    manifest_paths = [root_manifest]
    root_text = read_file(root_manifest)
    if root_text is not None:
        root_data = tomllib.loads(root_text)
        for member in root_data.get("workspace", {}).get("members", []):
            member_path = str(member).replace("\\", "/").strip("/")
            manifest_paths.append(f"{prefix}{member_path}/Cargo.toml")

    def add_section(path: str, table: dict) -> None:
        for key, spec in table.items():
            pkg_name = str(spec.get("package", key)) if isinstance(spec, dict) else key
            pin = _check_cargo_dep_spec(path, pkg_name, spec)
            if pin is not None:
                pins.setdefault(pkg_name, []).append(pin)

    for path in dict.fromkeys(manifest_paths):
        text = read_file(path)
        if text is None:
            continue
        data = tomllib.loads(text)
        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            if isinstance(data.get(section), dict):
                add_section(path, data[section])
        ws_deps = data.get("workspace", {}).get("dependencies")
        if isinstance(ws_deps, dict):
            add_section(path, ws_deps)
        targets = data.get("target", {})
        if isinstance(targets, dict):
            for target_table in targets.values():
                if not isinstance(target_table, dict):
                    continue
                for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                    if isinstance(target_table.get(section), dict):
                        add_section(path, target_table[section])
    return pins


def collect_pubspec_manifest_pins(
    lockfile: str,
    read_file: Callable[[str], str | None],
) -> dict[str, list[ManifestPin]]:
    pins: dict[str, list[ManifestPin]] = {}
    root_dir = PurePosixPath(lockfile.replace("\\", "/")).parent
    manifest = "pubspec.yaml" if str(root_dir) == "." else f"{root_dir}/pubspec.yaml"
    text = read_file(manifest)
    if text is None:
        return pins

    in_deps = False
    current_name: str | None = None
    scalar_spec: str | None = None
    nested: dict[str, str] = {}

    def flush() -> None:
        if current_name is None or "path" in nested or "sdk" in nested:
            return
        if "git" in nested or any(k in nested for k in ("url", "ref")):
            ref = nested.get("ref", "")
            ok = bool(SHA1_HEX_RE.match(ref))
            pins.setdefault(current_name, []).append(
                ManifestPin(
                    manifest,
                    current_name,
                    f"git#{ref}" if ok else (ref or "<missing>"),
                    ok,
                    "" if ok else "pubspec git dependency must pin a 40-char commit `ref`",
                )
            )
            return
        raw = (scalar_spec if scalar_spec is not None else nested.get("version", "")).strip()
        ok = is_exact_version(raw)
        pins.setdefault(current_name, []).append(
            ManifestPin(
                manifest,
                current_name,
                raw or "<empty>",
                ok,
                "" if ok else f"pubspec dependency must pin an exact version, got {raw!r}",
            )
        )

    for raw_line in text.splitlines():
        if not raw_line.strip() or raw_line.lstrip().startswith("#"):
            continue
        indent = len(raw_line) - len(raw_line.lstrip(" "))
        stripped = raw_line.strip()
        if indent == 0:
            if in_deps:
                flush()
                current_name = None
            in_deps = stripped in (
                "dependencies:",
                "dev_dependencies:",
                "dependency_overrides:",
            )
            continue
        if not in_deps:
            continue
        if indent == 2 and ":" in stripped:
            flush()
            key, val = stripped.split(":", 1)
            current_name = unquote(key)
            scalar_spec = unquote(val) if val.strip() else None
            nested = {}
            continue
        if current_name is not None and indent >= 4 and ":" in stripped:
            key, val = stripped.split(":", 1)
            nested[key.strip()] = unquote(val)

    flush()
    return pins


def collect_npm_manifest_pins(
    lockfile: str,
    read_file: Callable[[str], str | None],
) -> dict[str, list[ManifestPin]]:
    pins: dict[str, list[ManifestPin]] = {}
    root_dir = PurePosixPath(lockfile.replace("\\", "/")).parent
    manifest = "package.json" if str(root_dir) == "." else f"{root_dir}/package.json"
    text = read_file(manifest)
    if text is None:
        return pins
    data = json.loads(text)
    for section in (
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ):
        table = data.get(section)
        if not isinstance(table, dict):
            continue
        for name, raw_spec in table.items():
            spec = str(raw_spec).strip()
            if spec.startswith(("workspace:", "file:", "link:")):
                continue
            target_name = str(name)
            version_spec = spec
            if version_spec.startswith("npm:"):
                target_name, version_spec = split_name_and_spec(version_spec[4:])
            if version_spec.startswith(("git+", "git://", "github:", "gitlab:", "bitbucket:")):
                ok = git_sha_from_url(version_spec) is not None
                reason = "" if ok else "npm git dependency must pin a 40-char commit SHA"
            elif is_exact_version(version_spec):
                ok = True
                reason = ""
            else:
                ok = False
                reason = f"package.json dependency must pin an exact version, got {spec!r}"
            pins.setdefault(target_name, []).append(
                ManifestPin(manifest, target_name, spec, ok, reason)
            )
    return pins


def ecosystem_for_manifest(rel_path: str) -> str | None:
    name = PurePosixPath(rel_path.replace("\\", "/")).name
    if name == "Cargo.toml":
        return "cargo"
    if name == "pubspec.yaml":
        return "pub"
    if name == "package.json":
        return "npm"
    return None


def collect_single_manifest_pins(
    manifest_path: str,
    ecosystem: str,
    text: str,
) -> dict[str, list[ManifestPin]]:
    normalized = manifest_path.replace("\\", "/")
    reader: Callable[[str], str | None] = lambda p: text if p == normalized else None
    if ecosystem == "cargo":
        data = tomllib.loads(text)
        pins: dict[str, list[ManifestPin]] = {}

        def add_section(table: dict) -> None:
            for key, spec in table.items():
                pkg_name = str(spec.get("package", key)) if isinstance(spec, dict) else key
                pin = _check_cargo_dep_spec(normalized, pkg_name, spec)
                if pin is not None:
                    pins.setdefault(pkg_name, []).append(pin)

        for section in ("dependencies", "dev-dependencies", "build-dependencies"):
            if isinstance(data.get(section), dict):
                add_section(data[section])
        ws_deps = data.get("workspace", {}).get("dependencies")
        if isinstance(ws_deps, dict):
            add_section(ws_deps)
        targets = data.get("target", {})
        if isinstance(targets, dict):
            for target_table in targets.values():
                if not isinstance(target_table, dict):
                    continue
                for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                    if isinstance(target_table.get(section), dict):
                        add_section(target_table[section])
        return pins
    if ecosystem == "pub":
        return collect_pubspec_manifest_pins(normalized, reader)
    if ecosystem == "npm":
        return collect_npm_manifest_pins(normalized, reader)
    return {}
