#!/usr/bin/env python3
"""Audit Traditional Chinese wording shared by the four Alera surfaces."""

from __future__ import annotations

import argparse
import json
import sys
from collections import Counter
from pathlib import Path
from typing import Iterable

from zh_tw_wording_catalogs import (
    ROOT,
    SURFACES,
    SURFACE_LABELS,
    CatalogError,
    find_mismatches,
    load_catalogs,
)

BASELINE_PATH = ROOT / "tool" / "quality" / "zh_tw_wording_baseline.json"
EXCEPTIONS_PATH = ROOT / "tool" / "quality" / "zh_tw_wording_exceptions.json"
TERMS_PATH = ROOT / "tool" / "quality" / "zh_tw_wording_terms.json"
REPORT_PATH = ROOT / "docs" / "refactor" / "wording-zh-tw.md"

class WordingError(RuntimeError):
    pass


def _load_json(path: Path, default: dict[str, object]) -> dict[str, object]:
    if not path.exists():
        return default
    value = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(value, dict):
        raise WordingError(f"{path.relative_to(ROOT)} must contain a JSON object")
    return value


def _terms() -> dict[str, dict[str, str]]:
    raw = _load_json(TERMS_PATH, {})
    terms = raw.get("terms", {})
    if not isinstance(terms, dict):
        raise WordingError(f"{TERMS_PATH.relative_to(ROOT)} must define an object named 'terms'")
    result = {}
    for source, entry in terms.items():
        if not isinstance(entry, dict) or not entry.get("recommended") or not entry.get("reason"):
            raise WordingError(f"Term {source!r} needs a recommendation and a reason")
        result[source] = {"recommended": str(entry["recommended"]), "reason": str(entry["reason"])}
    return result


def _exceptions() -> dict[str, str]:
    raw = _load_json(EXCEPTIONS_PATH, {"exceptions": []})
    entries = raw.get("exceptions", [])
    if not isinstance(entries, list):
        raise WordingError(f"{EXCEPTIONS_PATH.relative_to(ROOT)} must define an array named 'exceptions'")
    result = {}
    for entry in entries:
        if not isinstance(entry, dict) or not entry.get("source") or not entry.get("reason"):
            raise WordingError("Each wording exception needs a source and a non-empty reason")
        result[str(entry["source"])] = str(entry["reason"])
    return result


def _validate_terms(catalogs: dict[str, dict[str, str]], terms: dict[str, dict[str, str]]) -> list[str]:
    issues = []
    for source, entry in terms.items():
        expected = entry["recommended"]
        found = False
        for surface in SURFACES:
            actual = catalogs[surface].get(source)
            if actual is None:
                continue
            found = True
            if actual != expected:
                issues.append(
                    f"{SURFACE_LABELS[surface]} {source!r}: expected {expected!r}, found {actual!r}"
                )
        if not found:
            issues.append(f"Canonical term source {source!r} is absent from every surface")
    return issues


def _validate_exceptions(records: list[dict[str, object]], exceptions: dict[str, str]) -> list[str]:
    active_sources = {str(record["source"]) for record in records}
    return [
        f"Exception {source!r} is no longer a wording mismatch; remove or revise it."
        for source in exceptions
        if source not in active_sources
    ]


def _baseline_payload(records: list[dict[str, object]]) -> str:
    return json.dumps({"version": 1, "entries": records}, ensure_ascii=False, indent=2) + "\n"


def _baseline_records() -> list[dict[str, object]]:
    raw = _load_json(BASELINE_PATH, {"version": 1, "entries": []})
    entries = raw.get("entries", [])
    if not isinstance(entries, list):
        raise WordingError(f"{BASELINE_PATH.relative_to(ROOT)} must define an array named 'entries'")
    return entries


def _baseline_issues(
    actual: list[dict[str, object]], expected: list[dict[str, object]]
) -> list[str]:
    actual_by_source = {str(entry["source"]): entry for entry in actual}
    expected_by_source = {str(entry["source"]): entry for entry in expected}
    issues = []
    for source in sorted(actual_by_source.keys() - expected_by_source.keys()):
        issues.append(f"New wording mismatch: {source!r}")
    for source in sorted(expected_by_source.keys() - actual_by_source.keys()):
        issues.append(f"Resolved or removed mismatch: {source!r}; refresh the baseline and report.")
    for source in sorted(actual_by_source.keys() & expected_by_source.keys()):
        if actual_by_source[source] != expected_by_source[source]:
            issues.append(f"Changed surface translations for {source!r}")
    return issues


def _cell(value: str) -> str:
    return (
        value.replace("&", "&amp;")
        .replace("<", "&lt;")
        .replace(">", "&gt;")
        .replace("|", r"\|")
        .replace("\r\n", "<br>")
        .replace("\n", "<br>")
    )


def _recommendation(
    source: str,
    translations: dict[str, str],
    terms: dict[str, dict[str, str]],
) -> str:
    if source in terms:
        return terms[source]["recommended"]
    counts = Counter(translations.values())
    value, count = counts.most_common(1)[0]
    if count >= 2 and (len(counts) == 1 or count > counts.most_common(2)[1][1]):
        return f"建議參考：{value}"
    return "暫不統一，待人工確認"


def render_report(
    catalogs: dict[str, dict[str, str]],
    records: list[dict[str, object]],
    terms: dict[str, dict[str, str]],
    exceptions: dict[str, str],
) -> str:
    lines = [
        "# 繁體中文用詞差異",
        "",
        "此清單由 `python tool/quality/zh_tw_wording.py --update` 產生，`--check` 會比對經典版、手機、網頁與 GPUI 的繁體中文目錄。",
        "共用管理 UI 目錄併入各版本的字串範圍；有應用程式專屬譯文時以該譯文為準。英文字串至少出現在兩個版本且譯文不同時才列出。",
        "掃描範圍是有明確英文來源鍵的靜態目錄；依執行值組合的動態翻譯規則不會展開。",
        "",
        "## 已統一用詞",
        "",
        "| 英文原文 | 統一用詞 | 適用版本 | 理由 |",
        "| --- | --- | --- | --- |",
    ]
    for source, entry in sorted(terms.items(), key=lambda item: item[0].casefold()):
        surfaces = [
            SURFACE_LABELS[surface]
            for surface in SURFACES
            if source in catalogs[surface]
        ]
        lines.append(
            f"| {_cell(source)} | {_cell(entry['recommended'])} | "
            f"{_cell('、'.join(surfaces))} | {_cell(entry['reason'])} |"
        )

    lines.extend(
        [
            "",
            "## 繁中譯法不同的原文",
            "",
            "語境例外列出保留的理由；其他項目只供檢視，本批不自動改動。`待確認` 表示目前沒有足夠把握統一，不代表已判定為不同語境。",
            "",
            "| 英文原文 | 經典版 | 手機 | 網頁 | GPUI | 建議用詞 | 語境不同而保留 |",
            "| --- | --- | --- | --- | --- | --- | --- |",
        ]
    )
    for record in records:
        source = str(record["source"])
        translations = record["translations"]
        assert isinstance(translations, dict)
        cells = [
            _cell(str(translations.get(surface, "（未收錄）")))
            for surface in SURFACES
        ]
        reason = exceptions.get(source)
        context = f"是：{reason}" if reason else "待確認"
        lines.append(
            f"| {_cell(source)} | {' | '.join(cells)} | "
            f"{_cell(_recommendation(source, translations, terms))} | {_cell(context)} |"
        )
    if not records:
        lines.append("| 無 | - | - | - | - | - | - |")
    lines.extend(
        [
            "",
            "## 檢查規則",
            "",
            "檢查會阻擋已統一詞彙的譯文偏離、既有差異內容改變或新增差異。確認差異確實來自不同語境時，才在 `tool/quality/zh_tw_wording_exceptions.json` 加入逐項原因；修正或審核後以 `--update` 更新基準與本清單。",
            "",
            "本次沒有執行 Flutter、Dart 或 Cargo 測試；此清單只反映靜態目錄比對結果。",
            "",
        ]
    )
    return "\n".join(lines)


def _discover(records: Iterable[dict[str, object]]) -> None:
    entries = list(records)
    print(f"Found {len(entries)} Traditional Chinese wording mismatches.")
    for record in entries:
        translations = record["translations"]
        assert isinstance(translations, dict)
        details = " | ".join(
            f"{SURFACE_LABELS[surface]}={translations[surface]}"
            for surface in SURFACES
            if surface in translations
        )
        print(f"{record['source']} | {details}")


def _write_update(
    catalogs: dict[str, dict[str, str]],
    records: list[dict[str, object]],
    terms: dict[str, dict[str, str]],
    exceptions: dict[str, str],
) -> None:
    issues = _validate_terms(catalogs, terms) + _validate_exceptions(records, exceptions)
    if issues:
        raise WordingError("\n".join(issues))
    BASELINE_PATH.write_text(_baseline_payload(records), encoding="utf-8")
    REPORT_PATH.write_text(render_report(catalogs, records, terms, exceptions), encoding="utf-8")
    print(f"Wrote a baseline for {len(records)} current mismatches to {BASELINE_PATH.relative_to(ROOT)}")
    print(f"Wrote {REPORT_PATH.relative_to(ROOT)}")


def _check(
    catalogs: dict[str, dict[str, str]],
    records: list[dict[str, object]],
    terms: dict[str, dict[str, str]],
    exceptions: dict[str, str],
) -> None:
    issues = _validate_terms(catalogs, terms)
    issues.extend(_validate_exceptions(records, exceptions))
    issues.extend(_baseline_issues(records, _baseline_records()))
    expected_report = render_report(catalogs, records, terms, exceptions)
    if not REPORT_PATH.exists() or REPORT_PATH.read_text(encoding="utf-8") != expected_report:
        issues.append(f"{REPORT_PATH.relative_to(ROOT)} is stale; run with --update after review.")
    if issues:
        raise WordingError("\n".join(issues))
    print(f"Passed: {len(records)} known wording differences; {len(terms)} canonical terms checked.")


def main() -> int:
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="fail when reviewed wording changes")
    mode.add_argument("--update", action="store_true", help="refresh the baseline and report after review")
    mode.add_argument("--discover", action="store_true", help="print current wording differences")
    args = parser.parse_args()

    try:
        catalogs = load_catalogs()
        records = find_mismatches(catalogs)
        if args.discover:
            _discover(records)
            return 0
        terms = _terms()
        exceptions = _exceptions()
        if args.update:
            _write_update(catalogs, records, terms, exceptions)
        else:
            _check(catalogs, records, terms, exceptions)
    except (OSError, ValueError, CatalogError, WordingError) as error:
        print(f"Traditional Chinese wording check failed:\n{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
