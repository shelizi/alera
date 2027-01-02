"""Lockfile parsers for tool/quality/dependency_guard.py."""

from __future__ import annotations

import json
import re
import tomllib
from dataclasses import dataclass
from pathlib import PurePosixPath

CRATES_IO_SOURCE = "registry+https://github.com/rust-lang/crates.io-index"
PUB_DEV_URL = "https://pub.dev"
NPM_OFFICIAL_HOST = "registry.npmjs.org"

EXACT_VERSION_RE = re.compile(
    r"^[0-9]+(?:\.[0-9]+)*(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$"
)
SHA1_HEX_RE = re.compile(r"^[0-9a-fA-F]{40}$")
IGNORED_PREFIXES = ("reference_projects/", ".coding-tools-format/")


@dataclass(frozen=True)
class LockedPackage:
    ecosystem: str
    lockfile: str
    name: str
    version: str
    source_kind: str  # registry, git, local, sdk, url, unknown
    source: str
    checksum: str | None = None
    resolved_ref: str | None = None

    @property
    def diff_key(self) -> tuple[str, str, str, str]:
        return (self.name, self.version, self.source_kind, self.source)

    @property
    def is_third_party(self) -> bool:
        return self.source_kind not in ("local", "sdk")


def is_ignored_path(rel_path: str) -> bool:
    normalized = rel_path.replace("\\", "/")
    return any(normalized.startswith(prefix) for prefix in IGNORED_PREFIXES)


def ecosystem_for_lockfile(rel_path: str) -> str | None:
    name = PurePosixPath(rel_path.replace("\\", "/")).name
    if name == "Cargo.lock":
        return "cargo"
    if name == "pubspec.lock":
        return "pub"
    if name in ("package-lock.json", "npm-shrinkwrap.json", "bun.lock", "yarn.lock", "pnpm-lock.yaml", "bun.lockb"):
        return "npm"
    return None


def is_exact_version(value: str) -> bool:
    return bool(EXACT_VERSION_RE.match(value.strip()))


def unquote(value: str) -> str:
    value = value.strip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
        return value[1:-1]
    return value


def split_name_and_spec(spec: str) -> tuple[str, str]:
    idx = spec.find("@", 1) if spec.startswith("@") else spec.find("@")
    return (spec, "") if idx == -1 else (spec[:idx], spec[idx + 1 :])


def git_sha_from_url(url: str) -> str | None:
    if "#" not in url:
        return None
    frag = url.rsplit("#", 1)[1].strip()
    return frag if SHA1_HEX_RE.match(frag) else None


def strip_jsonc(text: str) -> str:
    """Removes JS comments and trailing commas without touching string contents."""
    out: list[str] = []
    i, n, in_str = 0, len(text), False
    while i < n:
        ch = text[i]
        if in_str:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(text[i + 1])
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
        elif ch == '"':
            in_str = True
            out.append(ch)
            i += 1
        elif ch == "/" and i + 1 < n and text[i + 1] == "/":
            end = text.find("\n", i + 2)
            i = n if end == -1 else end
        elif ch == "/" and i + 1 < n and text[i + 1] == "*":
            end = text.find("*/", i + 2)
            i = n if end == -1 else end + 2
        else:
            out.append(ch)
            i += 1
    cleaned = "".join(out)
    result: list[str] = []
    i, n, in_str = 0, len(cleaned), False
    while i < n:
        ch = cleaned[i]
        if in_str:
            result.append(ch)
            if ch == "\\" and i + 1 < n:
                result.append(cleaned[i + 1])
                i += 2
                continue
            if ch == '"':
                in_str = False
        elif ch == '"':
            in_str = True
            result.append(ch)
        elif ch == ",":
            j = i + 1
            while j < n and cleaned[j] in " \t\r\n":
                j += 1
            if not (j < n and cleaned[j] in "}]"):
                result.append(ch)
        else:
            result.append(ch)
        i += 1
    return "".join(result)


def parse_lockfile(rel_path: str, content: str) -> list[LockedPackage]:
    name = PurePosixPath(rel_path.replace("\\", "/")).name
    if name == "Cargo.lock":
        return parse_cargo_lock(rel_path, content)
    if name == "pubspec.lock":
        return parse_pubspec_lock(rel_path, content)
    if name in ("package-lock.json", "npm-shrinkwrap.json"):
        return parse_package_lock(rel_path, content)
    if name == "bun.lock":
        return parse_bun_lock(rel_path, content)
    if name == "yarn.lock":
        return parse_yarn_lock(rel_path, content)
    if name == "pnpm-lock.yaml":
        return parse_pnpm_lock(rel_path, content)
    raise ValueError(f"Unsupported lockfile format: {rel_path}")


def parse_cargo_lock(lockfile: str, content: str) -> list[LockedPackage]:
    packages: list[LockedPackage] = []
    for entry in tomllib.loads(content).get("package", []):
        source = entry.get("source")
        checksum = entry.get("checksum")
        if not source:
            kind, src, ref = "local", "", None
        elif str(source).startswith("registry+"):
            kind, src, ref = "registry", str(source), None
        elif str(source).startswith("git+"):
            src = str(source)
            kind, ref = "git", (src.rsplit("#", 1)[1] if "#" in src else None)
        else:
            kind, src, ref = "unknown", str(source), None
        packages.append(
            LockedPackage(
                "cargo", lockfile, str(entry.get("name", "")), str(entry.get("version", "")),
                kind, src, str(checksum) if checksum is not None else None, ref,
            )
        )
    return packages


def parse_pubspec_lock(lockfile: str, content: str) -> list[LockedPackage]:
    packages: list[LockedPackage] = []
    in_packages, current_name, in_desc = False, None, False
    fields: dict[str, str] = {}
    desc: dict[str, str] = {}

    def flush() -> None:
        if current_name is None:
            return
        source = fields.get("source", "unknown")
        version = fields.get("version", "")
        if source == "hosted":
            packages.append(
                LockedPackage(
                    "pub", lockfile, desc.get("name", current_name), version,
                    "registry", desc.get("url", "").rstrip("/"), desc.get("sha256"),
                )
            )
        elif source == "git":
            packages.append(
                LockedPackage(
                    "pub", lockfile, current_name, version,
                    "git", desc.get("url", ""), resolved_ref=desc.get("resolved-ref"),
                )
            )
        elif source in ("path", "sdk"):
            packages.append(
                LockedPackage("pub", lockfile, current_name, version, "local" if source == "path" else "sdk", source)
            )
        else:
            packages.append(LockedPackage("pub", lockfile, current_name, version, "unknown", source))

    for raw_line in content.splitlines():
        if not raw_line.strip() or raw_line.lstrip().startswith("#"):
            continue
        indent = len(raw_line) - len(raw_line.lstrip(" "))
        stripped = raw_line.strip()
        if indent == 0:
            if in_packages:
                flush()
                current_name = None
            in_packages = stripped == "packages:"
        elif not in_packages:
            continue
        elif indent == 2 and stripped.endswith(":"):
            flush()
            current_name, in_desc, fields, desc = unquote(stripped[:-1]), False, {}, {}
        elif current_name is None:
            continue
        elif indent == 4 and ":" in stripped:
            key, val = stripped.split(":", 1)
            key = key.strip()
            if key == "description":
                in_desc = True
                if val.strip():
                    desc["_scalar"] = unquote(val)
            else:
                in_desc = False
                fields[key] = unquote(val)
        elif indent == 6 and in_desc and ":" in stripped:
            key, val = stripped.split(":", 1)
            desc[key.strip()] = unquote(val)

    flush()
    return packages


def _classify_npm_source(resolved: str | None) -> tuple[str, str, str | None]:
    if not resolved:
        return ("registry", f"https://{NPM_OFFICIAL_HOST}", None)
    if resolved.startswith(("file:", "link:", "workspace:")):
        return ("local", resolved, None)
    if resolved.startswith(("git+", "git://", "github:", "gitlab:", "bitbucket:")):
        return ("git", resolved, git_sha_from_url(resolved))
    if resolved.startswith(("https://", "http://")):
        host = resolved.split("://", 1)[1].split("/", 1)[0]
        return ("registry" if host == NPM_OFFICIAL_HOST else "url", resolved, None)
    return ("unknown", resolved, None)


def parse_package_lock(lockfile: str, content: str) -> list[LockedPackage]:
    data = json.loads(content)
    packages: list[LockedPackage] = []
    if isinstance(data.get("packages"), dict):
        for pkg_path, entry in data["packages"].items():
            if pkg_path == "" or not isinstance(entry, dict) or entry.get("link"):
                continue
            name = str(entry.get("name") or (pkg_path.rsplit("node_modules/", 1)[1] if "node_modules/" in pkg_path else pkg_path))
            resolved = entry.get("resolved")
            kind, src, ref = _classify_npm_source(str(resolved) if resolved is not None else None)
            integrity = entry.get("integrity")
            packages.append(
                LockedPackage("npm", lockfile, name, str(entry.get("version", "")), kind, src, str(integrity) if integrity is not None else None, ref)
            )
        return packages

    def walk(deps: dict) -> None:
        for name, entry in deps.items():
            if not isinstance(entry, dict):
                continue
            version = str(entry.get("version", ""))
            resolved = entry.get("resolved")
            raw_src = str(resolved) if resolved is not None else (version if "://" in version or version.startswith(("git+", "file:")) else None)
            kind, src, ref = _classify_npm_source(raw_src)
            integrity = entry.get("integrity")
            packages.append(
                LockedPackage("npm", lockfile, str(name), version, kind, src, str(integrity) if integrity is not None else None, ref)
            )
            if isinstance(entry.get("dependencies"), dict):
                walk(entry["dependencies"])

    if isinstance(data.get("dependencies"), dict):
        walk(data["dependencies"])
    return packages


def parse_bun_lock(lockfile: str, content: str) -> list[LockedPackage]:
    entries = json.loads(strip_jsonc(content)).get("packages", {})
    if not isinstance(entries, dict):
        return []
    packages: list[LockedPackage] = []
    for value in entries.values():
        if not isinstance(value, list) or not value:
            continue
        spec = str(value[0])
        registry_url = str(value[1]) if len(value) > 1 and value[1] else ""
        integrity = str(value[3]) if len(value) > 3 and value[3] else None
        pkg_name, version = split_name_and_spec(spec)
        if version.startswith("npm:"):
            pkg_name, version = split_name_and_spec(version[4:])
        if version.startswith(("workspace:", "file:", "link:")):
            kind, src, ref = ("local", version, None)
        elif version.startswith(("git+", "git://", "github:", "gitlab:", "bitbucket:")):
            kind, src, ref = ("git", version, git_sha_from_url(version))
        elif version.startswith(("https://", "http://")):
            kind, src, ref = _classify_npm_source(version)
        elif registry_url:
            kind, src, ref = _classify_npm_source(registry_url)
        else:
            kind, src, ref = ("registry", f"https://{NPM_OFFICIAL_HOST}", None)
        packages.append(LockedPackage("npm", lockfile, pkg_name, version, kind, src, integrity, ref))
    return packages


def parse_yarn_lock(lockfile: str, content: str) -> list[LockedPackage]:
    packages: list[LockedPackage] = []
    header: str | None = None
    fields: dict[str, str] = {}

    def flush() -> None:
        if not header or header == "__metadata":
            return
        first = unquote(header.split(",", 1)[0].strip())
        if "@npm:" in first:
            name = first.split("@npm:", 1)[0]
        elif "@workspace:" in first:
            packages.append(LockedPackage("npm", lockfile, first.split("@workspace:", 1)[0], fields.get("version", ""), "local", "workspace:"))
            return
        else:
            name, _ = split_name_and_spec(first)
        resolved = fields.get("resolved") or fields.get("resolution")
        integrity = fields.get("integrity") or fields.get("checksum")
        kind, src, ref = _classify_npm_source(resolved)
        packages.append(LockedPackage("npm", lockfile, name, fields.get("version", ""), kind, src, integrity, ref))

    for raw_line in content.splitlines():
        if not raw_line.strip() or raw_line.lstrip().startswith("#"):
            continue
        if not raw_line.startswith((" ", "\t")) and raw_line.rstrip().endswith(":"):
            flush()
            header, fields = raw_line.rstrip()[:-1], {}
            continue
        if header is None:
            continue
        stripped = raw_line.strip()
        if ":" in stripped and stripped.split(":", 1)[0].strip() in ("resolution", "checksum", "version", "resolved", "integrity"):
            key, val = stripped.split(":", 1)
            fields[key.strip()] = unquote(val)
        elif " " in stripped:
            key, val = stripped.split(None, 1)
            if key in ("version", "resolved", "integrity", "checksum"):
                fields[key] = unquote(val)

    flush()
    return packages


def parse_pnpm_lock(lockfile: str, content: str) -> list[LockedPackage]:
    packages: list[LockedPackage] = []
    in_packages, current_key, integrity, tarball = False, None, None, None

    def flush() -> None:
        if current_key is None:
            return
        key = unquote(current_key).lstrip("/").split("(", 1)[0]
        name, version = split_name_and_spec(key)
        if version.startswith(("file:", "link:", "workspace:")):
            kind, src, ref = ("local", version, None)
        elif version.startswith(("git+", "git://", "github:")):
            kind, src, ref = ("git", version, git_sha_from_url(version))
        else:
            kind, src, ref = _classify_npm_source(tarball)
        packages.append(LockedPackage("npm", lockfile, name, version, kind, src, integrity, ref))

    for raw_line in content.splitlines():
        if not raw_line.strip() or raw_line.lstrip().startswith("#"):
            continue
        indent = len(raw_line) - len(raw_line.lstrip(" "))
        stripped = raw_line.strip()
        if indent == 0:
            if in_packages:
                flush()
                current_key = None
            in_packages = stripped == "packages:"
        elif not in_packages:
            continue
        elif indent == 2 and stripped.endswith(":"):
            flush()
            current_key, integrity, tarball = stripped[:-1], None, None
        else:
            if "integrity:" in stripped:
                integrity = unquote(stripped.split("integrity:", 1)[1].split(",", 1)[0].rstrip("}"))
            if "tarball:" in stripped:
                tarball = unquote(stripped.split("tarball:", 1)[1].split(",", 1)[0].rstrip("}"))

    flush()
    return packages
