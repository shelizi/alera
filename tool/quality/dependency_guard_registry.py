"""Official registry queries and exception validation for dependency_guard.py."""

from __future__ import annotations

import json
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from datetime import date, datetime, timezone
from pathlib import Path

from dependency_guard_lockfiles import NPM_OFFICIAL_HOST

VALID_ECOSYSTEMS = frozenset({"cargo", "pub", "npm"})
VALID_ALLOW_RULES = frozenset({"age", "unpinned", "unverified"})
USER_AGENT = "alera-dependency-guard/1.0"
REQUEST_TIMEOUT_SECONDS = 10


@dataclass(frozen=True)
class ExceptionEntry:
    ecosystem: str
    name: str
    version: str
    reason: str
    expires: date
    allow: frozenset[str]


class RegistryLookupError(RuntimeError):
    """Raised when an official registry lookup cannot be verified."""


class SameOriginRedirectHandler(urllib.request.HTTPRedirectHandler):
    def __init__(self, expected_host: str) -> None:
        self._expected_host = expected_host

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        parsed = urllib.parse.urlparse(newurl)
        if parsed.scheme != "https" or parsed.hostname != self._expected_host:
            raise RegistryLookupError(
                f"blocked redirect outside official host {self._expected_host}: {newurl}"
            )
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def official_registry_url(ecosystem: str, name: str, version: str) -> tuple[str, str]:
    encoded_name = urllib.parse.quote(name, safe="")
    encoded_version = urllib.parse.quote(version, safe="")
    if ecosystem == "cargo":
        return (
            "crates.io",
            f"https://crates.io/api/v1/crates/{encoded_name}/{encoded_version}",
        )
    if ecosystem == "pub":
        return (
            "pub.dev",
            f"https://pub.dev/api/packages/{encoded_name}/versions/{encoded_version}",
        )
    if ecosystem == "npm":
        # The npm packument endpoint includes the `time` map; /{name}/{version} omits it.
        return (NPM_OFFICIAL_HOST, f"https://{NPM_OFFICIAL_HOST}/{encoded_name}")
    raise RegistryLookupError(f"unsupported ecosystem: {ecosystem}")


def fetch_json_official(expected_host: str, url: str) -> dict:
    parsed = urllib.parse.urlparse(url)
    if parsed.scheme != "https" or parsed.hostname != expected_host:
        raise RegistryLookupError(f"refused non-official registry URL: {url}")
    if parsed.query or parsed.fragment:
        raise RegistryLookupError(f"refused query parameters in registry URL: {url}")
    opener = urllib.request.build_opener(SameOriginRedirectHandler(expected_host))
    request = urllib.request.Request(
        url,
        headers={"Accept": "application/json", "User-Agent": USER_AGENT},
        method="GET",
    )
    try:
        with opener.open(request, timeout=REQUEST_TIMEOUT_SECONDS) as response:
            status = getattr(response, "status", 200)
            if status != 200:
                raise RegistryLookupError(f"HTTP {status} from {expected_host}")
            raw = response.read().decode("utf-8")
    except RegistryLookupError:
        raise
    except (urllib.error.URLError, TimeoutError, OSError, UnicodeDecodeError) as error:
        raise RegistryLookupError(f"network/read error from {expected_host}: {error}") from error
    try:
        payload = json.loads(raw)
    except json.JSONDecodeError as error:
        raise RegistryLookupError(f"invalid JSON from {expected_host}: {error}") from error
    if not isinstance(payload, dict):
        raise RegistryLookupError(f"unexpected JSON payload from {expected_host}")
    return payload


def parse_iso_timestamp(value: object) -> datetime:
    if not isinstance(value, str) or not value.strip():
        raise RegistryLookupError("missing publish timestamp")
    normalized = value.strip()
    if normalized.endswith("Z"):
        normalized = normalized[:-1] + "+00:00"
    try:
        parsed = datetime.fromisoformat(normalized)
    except ValueError as error:
        raise RegistryLookupError(f"invalid publish timestamp: {value!r}") from error
    if parsed.tzinfo is None:
        return parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc)


def extract_publish_timestamp(ecosystem: str, version: str, payload: dict) -> datetime:
    if ecosystem == "cargo":
        node = payload.get("version")
        if not isinstance(node, dict):
            raise RegistryLookupError("missing `version` object in crates.io response")
        return parse_iso_timestamp(node.get("created_at"))
    if ecosystem == "pub":
        return parse_iso_timestamp(payload.get("published"))
    if ecosystem == "npm":
        times = payload.get("time")
        if not isinstance(times, dict):
            raise RegistryLookupError("missing `time` map in npm registry response")
        if version not in times:
            raise RegistryLookupError(f"version {version} missing from npm `time` map")
        return parse_iso_timestamp(times.get(version))
    raise RegistryLookupError(f"unsupported ecosystem: {ecosystem}")


def load_exceptions(path: Path, today: date) -> tuple[list[ExceptionEntry], list[str]]:
    errors: list[str] = []
    if not path.exists():
        return ([], [f"Exceptions file is missing: {path}"])
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        return ([], [f"Failed to read exceptions file {path}: {error}"])
    if not isinstance(data, dict) or not isinstance(data.get("exceptions"), list):
        return ([], [f"Exceptions file {path} must contain an object with an `exceptions` list"])

    entries: list[ExceptionEntry] = []
    for index, raw in enumerate(data["exceptions"], 1):
        label = f"{path}: exception #{index}"
        if not isinstance(raw, dict):
            errors.append(f"{label} must be an object")
            continue
        ecosystem = str(raw.get("ecosystem", "")).strip()
        name = str(raw.get("name", "")).strip()
        version = str(raw.get("version", "")).strip()
        reason = str(raw.get("reason", "")).strip()
        expires_raw = str(raw.get("expires", "")).strip()
        allow_raw = raw.get("allow")
        if ecosystem not in VALID_ECOSYSTEMS:
            errors.append(f"{label}: invalid ecosystem {ecosystem!r}")
            continue
        if not name or not version:
            errors.append(f"{label}: `name` and `version` are required")
            continue
        if not reason:
            errors.append(f"{label} ({ecosystem} {name}@{version}): `reason` is required")
            continue
        try:
            expires = date.fromisoformat(expires_raw)
        except ValueError:
            errors.append(
                f"{label} ({ecosystem} {name}@{version}): `expires` must be YYYY-MM-DD, got {expires_raw!r}"
            )
            continue
        if expires < today:
            errors.append(
                f"{label} ({ecosystem} {name}@{version}): exception expired on {expires.isoformat()}"
            )
            continue
        if not isinstance(allow_raw, list) or not allow_raw:
            errors.append(
                f"{label} ({ecosystem} {name}@{version}): `allow` must be a non-empty list"
            )
            continue
        allow = frozenset(str(item).strip() for item in allow_raw)
        unknown_rules = allow - VALID_ALLOW_RULES
        if unknown_rules:
            errors.append(
                f"{label} ({ecosystem} {name}@{version}): unknown allow rules {sorted(unknown_rules)}"
            )
            continue
        entries.append(ExceptionEntry(ecosystem, name, version, reason, expires, allow))
    return (entries, errors)
