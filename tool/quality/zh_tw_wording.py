#!/usr/bin/env python3
"""Audit Traditional Chinese wording shared by the four Alera surfaces."""

from __future__ import annotations

import argparse
import json
import re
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


def _vocabulary() -> dict[str, dict[str, str]]:
    raw = _load_json(TERMS_PATH, {})
    entries = raw.get("vocabulary", {})
    if not isinstance(entries, dict):
        raise WordingError(f"{TERMS_PATH.relative_to(ROOT)} must define an object named 'vocabulary'")
    result = {}
    for term, entry in entries.items():
        if (
            not isinstance(entry, dict)
            or not entry.get("source_pattern")
            or not entry.get("canonical")
            or not entry.get("alternate_pattern")
            or not entry.get("reason")
        ):
            raise WordingError(
                f"Vocabulary term {term!r} needs source/alternate patterns, a canonical form, and a reason"
            )
        source_pattern = str(entry["source_pattern"])
        alternate_pattern = str(entry["alternate_pattern"])
        plural_pattern = str(entry.get("plural_pattern", ""))
        try:
            re.compile(source_pattern, re.IGNORECASE)
            re.compile(alternate_pattern, re.IGNORECASE)
            if plural_pattern:
                re.compile(plural_pattern, re.IGNORECASE)
        except re.error as error:
            raise WordingError(f"Invalid pattern for vocabulary term {term!r}: {error}") from error
        result[str(term)] = {
            "source_pattern": source_pattern,
            "canonical": str(entry["canonical"]),
            "alternate_pattern": alternate_pattern,
            "reason": str(entry["reason"]),
        }
        if plural_pattern:
            result[str(term)]["plural_pattern"] = plural_pattern
    return result


def _exceptions() -> dict[str, str]:
    raw = _load_json(EXCEPTIONS_PATH, {"exceptions": [], "term_exceptions": []})
    entries = raw.get("exceptions", [])
    if not isinstance(entries, list):
        raise WordingError(f"{EXCEPTIONS_PATH.relative_to(ROOT)} must define an array named 'exceptions'")
    result = {}
    for entry in entries:
        if not isinstance(entry, dict) or not entry.get("source") or not entry.get("reason"):
            raise WordingError("Each wording exception needs a source and a non-empty reason")
        result[str(entry["source"])] = str(entry["reason"])
    return result


def _term_exceptions() -> list[dict[str, object]]:
    raw = _load_json(EXCEPTIONS_PATH, {"exceptions": [], "term_exceptions": []})
    entries = raw.get("term_exceptions", [])
    if not isinstance(entries, list):
        raise WordingError(
            f"{EXCEPTIONS_PATH.relative_to(ROOT)} must define an array named 'term_exceptions'"
        )
    result = []
    for entry in entries:
        if not isinstance(entry, dict) or not entry.get("term") or not entry.get("reason"):
            raise WordingError("Each term exception needs a term and a non-empty reason")
        allow_plural = entry.get("allow_plural", False)
        if not isinstance(allow_plural, bool):
            raise WordingError("A term exception 'allow_plural' field must be boolean")
        selectors = []
        if entry.get("source"):
            selectors.append(("source", str(entry["source"])))
        sources = entry.get("sources")
        if sources is not None:
            if not isinstance(sources, list) or not sources or any(not source for source in sources):
                raise WordingError("A term exception 'sources' field must be a non-empty string array")
            selectors.extend(("source", str(source)) for source in sources)
        if entry.get("source_pattern"):
            pattern = str(entry["source_pattern"])
            try:
                re.compile(pattern, re.IGNORECASE)
            except re.error as error:
                raise WordingError(
                    f"Invalid term exception pattern for {entry['term']!r}: {error}"
                ) from error
            selectors.append(("source_pattern", pattern))
        if not selectors or (entry.get("source") and sources is not None) or (
            entry.get("source_pattern") and len(selectors) > 1
        ):
            raise WordingError(
                "Each term exception needs exactly one of 'source', 'sources', or 'source_pattern'"
            )
        for selector, value in selectors:
            result.append(
                {
                    "term": str(entry["term"]),
                    selector: value,
                    "reason": str(entry["reason"]),
                    "allow_plural": allow_plural,
                }
            )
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


def _term_exception_matches(
    source: str,
    term: str,
    exceptions: list[dict[str, object]],
) -> bool:
    for entry in exceptions:
        if entry["term"] != term:
            continue
        if entry.get("source") == source:
            return True
        pattern = entry.get("source_pattern")
        if pattern and re.search(pattern, source, re.IGNORECASE):
            return True
    return False


def _plural_exception_matches(
    source: str,
    term: str,
    exceptions: list[dict[str, object]],
) -> bool:
    for entry in exceptions:
        if entry["term"] != term or entry.get("allow_plural") is not True:
            continue
        if entry.get("source") == source:
            return True
        pattern = entry.get("source_pattern")
        if isinstance(pattern, str) and re.search(pattern, source, re.IGNORECASE):
            return True
    return False


def _validate_vocabulary(
    catalogs: dict[str, dict[str, str]],
    vocabulary: dict[str, dict[str, str]],
    exceptions: list[dict[str, object]],
) -> list[str]:
    issues = []
    for term, entry in vocabulary.items():
        source_pattern = re.compile(entry["source_pattern"], re.IGNORECASE)
        alternate_pattern = re.compile(entry["alternate_pattern"], re.IGNORECASE)
        plural_text = entry.get("plural_pattern")
        plural_pattern = re.compile(plural_text, re.IGNORECASE) if plural_text else None
        matched_source = False
        for surface in SURFACES:
            for source, translation in catalogs[surface].items():
                if not source_pattern.search(source):
                    continue
                matched_source = True
                alternate = alternate_pattern.search(translation)
                if alternate is not None and not _term_exception_matches(
                    source, term, exceptions
                ):
                    issues.append(
                        f"{SURFACE_LABELS[surface]} {source!r}: use {entry['canonical']!r} "
                        f"for {term}, found {alternate.group(0)!r}"
                    )
                if plural_pattern is not None:
                    plural = plural_pattern.search(translation)
                    if plural is not None and not _plural_exception_matches(
                        source, term, exceptions
                    ):
                        issues.append(
                            f"{SURFACE_LABELS[surface]} {source!r}: use singular "
                            f"{entry['canonical']!r} for {term}, found {plural.group(0)!r}"
                        )
        if not matched_source:
            issues.append(f"Vocabulary term {term!r} matches no source in any surface")
    return issues


def _validate_term_exceptions(
    catalogs: dict[str, dict[str, str]],
    vocabulary: dict[str, dict[str, str]],
    exceptions: list[dict[str, object]],
) -> list[str]:
    sources = set().union(*(catalog.keys() for catalog in catalogs.values()))
    issues = []
    for entry in exceptions:
        term = entry["term"]
        if term not in vocabulary:
            issues.append(f"Term exception references unknown vocabulary term {term!r}")
            continue
        term_pattern = re.compile(vocabulary[term]["source_pattern"], re.IGNORECASE)
        if entry.get("source") and entry["source"] not in sources:
            issues.append(f"Term exception source {entry['source']!r} is absent from every surface")
        if entry.get("source") and not term_pattern.search(entry["source"]):
            issues.append(
                f"Term exception source {entry['source']!r} does not match vocabulary term {term!r}"
            )
        pattern = entry.get("source_pattern")
        if pattern and not any(
            re.search(pattern, source, re.IGNORECASE) and term_pattern.search(source)
            for source in sources
        ):
            issues.append(
                f"Term exception pattern {pattern!r} does not match a {term!r} source"
            )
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
    vocabulary: dict[str, dict[str, str]],
    exceptions: dict[str, str],
    term_exceptions: list[dict[str, object]],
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
    for term, entry in sorted(vocabulary.items(), key=lambda item: item[0].casefold()):
        source_pattern = re.compile(entry["source_pattern"], re.IGNORECASE)
        surfaces = [
            SURFACE_LABELS[surface]
            for surface in SURFACES
            if any(source_pattern.search(source) for source in catalogs[surface])
        ]
        lines.append(
            f"| {_cell(term)} | {_cell(entry['canonical'])} | "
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
            "## 詞彙語境例外",
            "",
            "| 詞彙 | 英文原文／比對樣式 | 容許複數 | 保留理由 |",
            "| --- | --- | --- | --- |",
        ]
    )
    for entry in term_exceptions:
        source = entry.get("source")
        selector = (
            source
            if source is not None
            else f"符合樣式 `{entry['source_pattern']}`"
        )
        lines.append(
            f"| {_cell(str(entry['term']))} | {_cell(selector)} | "
            f"{'是' if entry.get('allow_plural') is True else '否'} | "
            f"{_cell(str(entry['reason']))} |"
        )
    if not term_exceptions:
        lines.append("| 無 | - | - |")
    lines.extend(
        [
            "",
            "## 檢查規則",
            "",
            "檢查會掃描各版本所有含詞彙原文的繁中目錄，阻擋同義詞偏離、未授權的複數形式、無理由的語境例外、既有差異內容改變或新增差異。確認差異確實來自不同語境時，才在 `tool/quality/zh_tw_wording_exceptions.json` 加入逐項原因；修正或審核後以 `--update` 更新基準與本清單。",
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
    vocabulary: dict[str, dict[str, str]],
    exceptions: dict[str, str],
    term_exceptions: list[dict[str, object]],
) -> None:
    issues = _validate_terms(catalogs, terms)
    issues.extend(_validate_vocabulary(catalogs, vocabulary, term_exceptions))
    issues.extend(_validate_term_exceptions(catalogs, vocabulary, term_exceptions))
    issues.extend(_validate_exceptions(records, exceptions))
    if issues:
        raise WordingError("\n".join(issues))
    BASELINE_PATH.write_text(_baseline_payload(records), encoding="utf-8")
    REPORT_PATH.write_text(
        render_report(catalogs, records, terms, vocabulary, exceptions, term_exceptions),
        encoding="utf-8",
    )
    print(f"Wrote a baseline for {len(records)} current mismatches to {BASELINE_PATH.relative_to(ROOT)}")
    print(f"Wrote {REPORT_PATH.relative_to(ROOT)}")


def _check(
    catalogs: dict[str, dict[str, str]],
    records: list[dict[str, object]],
    terms: dict[str, dict[str, str]],
    vocabulary: dict[str, dict[str, str]],
    exceptions: dict[str, str],
    term_exceptions: list[dict[str, object]],
) -> None:
    issues = _validate_terms(catalogs, terms)
    issues.extend(_validate_vocabulary(catalogs, vocabulary, term_exceptions))
    issues.extend(_validate_term_exceptions(catalogs, vocabulary, term_exceptions))
    issues.extend(_validate_exceptions(records, exceptions))
    issues.extend(_baseline_issues(records, _baseline_records()))
    expected_report = render_report(
        catalogs, records, terms, vocabulary, exceptions, term_exceptions
    )
    if not REPORT_PATH.exists() or REPORT_PATH.read_text(encoding="utf-8") != expected_report:
        issues.append(f"{REPORT_PATH.relative_to(ROOT)} is stale; run with --update after review.")
    if issues:
        raise WordingError("\n".join(issues))
    print(
        f"Passed: {len(records)} known wording differences; "
        f"{len(terms) + len(vocabulary)} canonical terms checked; "
        f"{len(term_exceptions)} contextual term exceptions reviewed."
    )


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
        vocabulary = _vocabulary()
        exceptions = _exceptions()
        term_exceptions = _term_exceptions()
        if args.update:
            _write_update(
                catalogs, records, terms, vocabulary, exceptions, term_exceptions
            )
        else:
            _check(
                catalogs, records, terms, vocabulary, exceptions, term_exceptions
            )
    except (OSError, ValueError, CatalogError, WordingError) as error:
        print(f"Traditional Chinese wording check failed:\n{error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
