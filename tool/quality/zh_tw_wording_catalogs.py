"""Read the Traditional Chinese catalogs used by Alera's four surfaces."""

from __future__ import annotations

import json
import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
LOCALIZATION_ROOT = ROOT / "lib" / "src" / "app" / "localization"
MOBILE_STRINGS = ROOT / "mobile" / "lib" / "src" / "app" / "localization" / "mobile_strings.dart"
WEB_LOCALIZATION_ROOT = ROOT / "web_app" / "lib" / "src" / "app" / "localization"
GPUI_LOCALE_ROOT = ROOT / "desktop_gpui" / "locales"
GPUI_SETTINGS_OVERRIDES = GPUI_LOCALE_ROOT / "settings_overrides.json"
MANAGEMENT_STRINGS = ROOT / "packages" / "alera_management_ui" / "l10n" / "management_strings"

SURFACES = ("classic", "mobile", "web", "gpui")
SURFACE_LABELS = {
    "classic": "經典版",
    "mobile": "手機",
    "web": "網頁",
    "gpui": "GPUI",
}

_DART_ARRAY_KEY = re.compile(
    r"(?m)^[ \t]*'(?P<key>(?:\\.|[^'\\])*)'[ \t]*:\s*(?:<String>\s*)?\["
)
_DART_ESCAPE = re.compile(r"\\(u\{[0-9A-Fa-f]+\}|u[0-9A-Fa-f]{4}|.)", re.DOTALL)
_DART_ENTRY = re.compile(r"'((?:\\.|[^'\\])*)'\s*:\s*'((?:\\.|[^'\\])*)'", re.DOTALL)


class CatalogError(RuntimeError):
    pass


def _unescape_dart(value: str) -> str:
    def replace(match: re.Match[str]) -> str:
        escape = match.group(1)
        if escape.startswith("u{"):
            return chr(int(escape[2:-1], 16))
        if escape.startswith("u"):
            return chr(int(escape[1:], 16))
        return {
            "\\": "\\",
            "'": "'",
            '"': '"',
            "$": "$",
            "n": "\n",
            "r": "\r",
            "t": "\t",
            "b": "\b",
            "f": "\f",
        }.get(escape, escape)

    return _DART_ESCAPE.sub(replace, value)


def _skip_dart_string(text: str, start: int) -> int:
    quote = text[start]
    index = start + 1
    while index < len(text):
        if text[index] == "\\":
            index += 2
        elif text[index] == quote:
            return index + 1
        else:
            index += 1
    raise CatalogError("Unterminated Dart string in localization array")


def _array_end(text: str, start: int) -> int:
    depth = 1
    index = start
    while index < len(text):
        if text.startswith("//", index):
            newline = text.find("\n", index + 2)
            index = len(text) if newline < 0 else newline + 1
            continue
        if text.startswith("/*", index):
            close = text.find("*/", index + 2)
            if close < 0:
                raise CatalogError("Unterminated Dart block comment in localization array")
            index = close + 2
            continue
        char = text[index]
        if char in "'\"":
            index = _skip_dart_string(text, index)
        elif char == "[":
            depth += 1
            index += 1
        elif char == "]":
            depth -= 1
            if depth == 0:
                return index
            index += 1
        else:
            index += 1
    raise CatalogError("Unterminated Dart localization array")


def _dart_strings(text: str) -> list[str]:
    values = []
    index = 0
    while index < len(text):
        if text.startswith("//", index):
            newline = text.find("\n", index + 2)
            index = len(text) if newline < 0 else newline + 1
            continue
        if text.startswith("/*", index):
            close = text.find("*/", index + 2)
            if close < 0:
                raise CatalogError("Unterminated Dart block comment in localization array")
            index = close + 2
            continue
        if text[index] in "'\"":
            end = _skip_dart_string(text, index)
            values.append(_unescape_dart(text[index + 1 : end - 1]))
            index = end
        else:
            index += 1
    return values


def extract_dart_string_arrays(text: str) -> dict[str, list[str]]:
    entries: dict[str, list[str]] = {}
    position = 0
    for match in _DART_ARRAY_KEY.finditer(text):
        if match.start() < position:
            continue
        end = _array_end(text, match.end())
        entries[_unescape_dart(match.group("key"))] = _dart_strings(
            text[match.end() : end]
        )
        position = end + 1
    return entries


def _classic_translations() -> dict[str, str]:
    declaration = re.compile(
        r"(?:static\s+)?const\s+Map\s*<\s*String\s*,\s*String\s*>\s+"
        r"(_traditionalChinese\w*)\s*=\s*(?:<\s*String\s*,\s*String\s*>\s*)?\{"
    )
    maps: dict[str, dict[str, str]] = {}
    bodies: dict[str, str] = {}
    for path in sorted(LOCALIZATION_ROOT.glob("*.dart")):
        text = path.read_text(encoding="utf-8")
        for match in declaration.finditer(text):
            closing = re.search(r"(?m)^[ \t]*\};[ \t]*$", text[match.end() :])
            if closing is None:
                raise CatalogError(f"Unterminated Traditional Chinese table in {path}")
            body = text[match.end() : match.end() + closing.start()]
            name = match.group(1)
            bodies[name] = body
            maps[name] = {
                _unescape_dart(source): _unescape_dart(target)
                for source, target in _DART_ENTRY.findall(body)
            }

    if "_traditionalChinese" not in maps:
        raise CatalogError("Could not find the Traditional Chinese table")

    result = dict(maps["_traditionalChinese"])
    for name in re.findall(r"\.\.\.(_traditionalChinese\w+)", bodies["_traditionalChinese"]):
        result.update(maps.get(name, {}))
    for name in (
        "_traditionalChineseSidebarReorder",
        "_traditionalChineseTabMenu",
        "_traditionalChineseSettingsExtra",
        "_traditionalChineseLeadSettings",
        "_traditionalChinesePeerAccess",
    ):
        for source, target in maps.get(name, {}).items():
            result.setdefault(source, target)
    return result


def _surface_from_dart_arrays(path: Path) -> dict[str, str]:
    result = {}
    for source, values in extract_dart_string_arrays(path.read_text(encoding="utf-8")).items():
        if values:
            result[source] = values[0]
    return result


def _management_translations() -> dict[str, str]:
    catalog: dict[str, list[str]] = {}

    def add(pairs: list[tuple[str, list[str]]]) -> None:
        for source, values in pairs:
            if source in catalog:
                raise CatalogError(f"Management string {source!r} appears twice")
            catalog[source] = values

    for path in sorted(MANAGEMENT_STRINGS.glob("*.json")):
        json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=add)
    return {source: values[0] for source, values in catalog.items() if values}


def _yaml_scalar(value: str) -> str:
    value = value.strip()
    if value.startswith('"'):
        return json.loads(value)
    if value.startswith("'") and value.endswith("'"):
        return value[1:-1].replace("''", "'")
    return value


def _gpui_yaml_translations(path: Path) -> dict[str, str]:
    result: dict[str, str] = {}
    source = None
    for line in path.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if line.startswith('"') and stripped.endswith(":"):
            source = json.loads(stripped[:-1])
            continue
        if source is None:
            continue
        match = re.match(r"^\s+zh-TW:\s*(.*)$", line)
        if match is not None:
            result[source] = _yaml_scalar(match.group(1))
    return result


def _gpui_translations() -> dict[str, str]:
    result: dict[str, str] = {}
    settings_catalog: dict[str, str] = {}
    for path in sorted(GPUI_LOCALE_ROOT.glob("*.yml")):
        translations = _gpui_yaml_translations(path)
        if path.name == "ui.yml":
            settings_catalog = translations
        result.update(translations)

    overrides = json.loads(GPUI_SETTINGS_OVERRIDES.read_text(encoding="utf-8"))
    if not isinstance(overrides, dict):
        raise CatalogError("GPUI settings overrides must be an object")
    for source, locales in overrides.items():
        if not isinstance(locales, dict) or "zh-TW" not in locales:
            continue
        translation = locales["zh-TW"]
        if not isinstance(translation, str):
            raise CatalogError(f"GPUI zh-TW override for {source!r} must be a string")
        generated = settings_catalog.get(source)
        if generated is None:
            raise CatalogError(f"GPUI settings override {source!r} is absent from generated ui.yml")
        if generated != translation:
            raise CatalogError(
                f"GPUI settings override {source!r} differs from generated ui.yml"
            )
        result[source] = translation
    return result


def load_catalogs() -> dict[str, dict[str, str]]:
    management = _management_translations()
    own_catalogs = {
        "classic": _classic_translations(),
        "mobile": _surface_from_dart_arrays(MOBILE_STRINGS),
        "web": {},
        "gpui": _gpui_translations(),
    }
    for path in sorted(WEB_LOCALIZATION_ROOT.glob("web_strings_*.dart")):
        if path.name != "web_strings.dart":
            own_catalogs["web"].update(_surface_from_dart_arrays(path))

    return {
        surface: {**management, **own_catalogs[surface]}
        for surface in SURFACES
    }


def find_mismatches(catalogs: dict[str, dict[str, str]]) -> list[dict[str, object]]:
    sources = set().union(*(catalog.keys() for catalog in catalogs.values()))
    records = []
    for source in sources:
        translations = {
            surface: catalogs[surface][source]
            for surface in SURFACES
            if source in catalogs[surface]
        }
        if len(translations) >= 2 and len(set(translations.values())) > 1:
            records.append({"source": source, "translations": translations})
    return sorted(
        records,
        key=lambda item: (str(item["source"]).casefold(), str(item["source"])),
    )
