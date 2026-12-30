import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from zh_tw_wording import (
    _baseline_issues,
    _validate_term_exceptions,
    _validate_vocabulary,
)
from zh_tw_wording_catalogs import (
    CatalogError,
    _gpui_translations,
    _yaml_scalar,
    extract_dart_string_arrays,
    find_mismatches,
)


class WordingParserTest(unittest.TestCase):
    def test_extracts_multiline_arrays_and_escaped_quotes(self):
        catalog = extract_dart_string_arrays(
            r"""
const strings = <String, List<String>>{
  'Close Tab': ['關閉分頁', '关闭标签页', 'タブを閉じる'],
  'What\'s new': [
    '顯示 ] 但不結束清單',
    '新功能',
    '新機能',
  ],
};
"""
        )

        self.assertEqual(catalog["Close Tab"][0], "關閉分頁")
        self.assertEqual(catalog["What's new"][0], "顯示 ] 但不結束清單")

    def test_finds_only_shared_sources_with_different_values(self):
        mismatches = find_mismatches(
            {
                "classic": {"Close Tab": "關閉分頁", "Classic only": "只在經典版"},
                "mobile": {"Close Tab": "關閉頁籤"},
                "web": {"Close Tab": "關閉分頁"},
                "gpui": {},
            }
        )

        self.assertEqual(
            mismatches,
            [
                {
                    "source": "Close Tab",
                    "translations": {
                        "classic": "關閉分頁",
                        "mobile": "關閉頁籤",
                        "web": "關閉分頁",
                    },
                }
            ],
        )

    def test_mismatch_order_is_stable_for_casefold_collisions(self):
        mismatches = find_mismatches(
            {
                "classic": {"Tag name": "標籤名稱", "Tag Name": "Tag 名稱"},
                "mobile": {"Tag name": "標籤", "Tag Name": "標籤名稱"},
                "web": {},
                "gpui": {},
            }
        )

        self.assertEqual(
            [record["source"] for record in mismatches],
            ["Tag Name", "Tag name"],
        )

    def test_yaml_scalar_reads_json_quoted_translations(self):
        self.assertEqual(_yaml_scalar('"顯示 \\"分頁\\""'), '顯示 "分頁"')

    def test_baseline_detects_new_changed_and_resolved_mismatches(self):
        current = [
            {"source": "New", "translations": {"classic": "新增", "mobile": "建立"}},
            {"source": "Changed", "translations": {"classic": "關閉", "mobile": "結束"}},
        ]
        baseline = [
            {"source": "Changed", "translations": {"classic": "關閉", "mobile": "關閉"}},
            {"source": "Resolved", "translations": {"classic": "完成", "mobile": "完畢"}},
        ]

        self.assertEqual(
            _baseline_issues(current, baseline),
            [
                "New wording mismatch: 'New'",
                "Resolved or removed mismatch: 'Resolved'; refresh the baseline and report.",
                "Changed surface translations for 'Changed'",
            ],
        )

    def test_vocabulary_rejects_unapproved_synonym_drift(self):
        catalogs = {
            "classic": {"Agent": "Agent"},
            "mobile": {"Agent": "代理"},
            "web": {},
            "gpui": {},
        }
        vocabulary = {
            "Agent": {
                "source_pattern": r"\bagents?\b",
                "canonical": "Agent",
                "alternate_pattern": "代理",
                "reason": "Use the canonical Agent term.",
            }
        }

        issues = _validate_vocabulary(catalogs, vocabulary, [])

        self.assertEqual(len(issues), 1)
        self.assertIn("手機", issues[0])
        self.assertIn("代理", issues[0])

    def test_vocabulary_rejects_plural_forms_except_named_pages_and_components(self):
        vocabulary = {
            "Agent": {
                "source_pattern": r"\bagents?\b",
                "canonical": "Agent",
                "alternate_pattern": "代理",
                "plural_pattern": r"(?<!\{)\bagents\b(?!\})",
                "reason": "Use singular Agent.",
            },
            "Profile": {
                "source_pattern": r"\bprofiles?\b",
                "canonical": "Profile",
                "alternate_pattern": "設定檔",
                "plural_pattern": r"(?<!\{)\bprofiles\b(?!\})",
                "reason": "Use singular Profile.",
            },
            "Tag": {
                "source_pattern": r"\btags?\b",
                "canonical": "Tag",
                "alternate_pattern": "標籤",
                "plural_pattern": r"(?<!\{)\btags\b(?!\})",
                "reason": "Use singular Tag.",
            },
        }
        skill_sentence = (
            "Install or update the CLI and Orchestration skills. "
            "The extra Agent Profiles skill is separate."
        )
        catalogs = {
            "classic": {
                "Agents": "Agents",
                "Select agents": "請 Agents 開啟終端機",
                "Profiles": "多個 Profiles",
                "Tags": "共 {total} 個 Tags",
                "Agent Profiles Skill": "Agent Profiles Skill",
                skill_sentence: "Agent Profiles Skill is separate.",
                "Agent Profile Tag placeholders": "{agents} {profiles} {tags}",
            },
            "mobile": {},
            "web": {},
            "gpui": {},
        }
        exceptions = [
            {
                "term": "Agent",
                "source": "Agents",
                "reason": "Navigation page title.",
                "allow_plural": True,
            },
            {
                "term": "Profile",
                "source": "Agent Profiles Skill",
                "reason": "Installable skill component name.",
                "allow_plural": True,
            },
            {
                "term": "Profile",
                "source": skill_sentence,
                "reason": "Refers to the named installable skill component.",
                "allow_plural": True,
            },
            {
                "term": "Tag",
                "source": "Tags",
                "reason": "Legacy contextual exception does not allow plural English.",
            },
        ]

        issues = _validate_vocabulary(catalogs, vocabulary, exceptions)

        self.assertEqual(len(issues), 3)
        self.assertTrue(any("Select agents" in issue for issue in issues))
        self.assertTrue(any("Profiles" in issue for issue in issues))
        self.assertTrue(any("Tags" in issue for issue in issues))
        self.assertEqual(_validate_term_exceptions(catalogs, vocabulary, exceptions), [])

    def test_vocabulary_allows_reasoned_context_exception(self):
        catalogs = {
            "classic": {"Management Agent": "管理代理"},
            "mobile": {},
            "web": {},
            "gpui": {},
        }
        vocabulary = {
            "Agent": {
                "source_pattern": r"\bagents?\b",
                "canonical": "Agent",
                "alternate_pattern": "代理",
                "reason": "Use the canonical Agent term.",
            }
        }
        exceptions = [
            {
                "term": "Agent",
                "source_pattern": r"\bmanagement\s+agent\b",
                "reason": "Preserve the localized feature name.",
            }
        ]

        self.assertEqual(_validate_vocabulary(catalogs, vocabulary, exceptions), [])
        self.assertEqual(_validate_term_exceptions(catalogs, vocabulary, exceptions), [])

    def test_branch_rule_covers_singular_words_without_matching_placeholders(self):
        vocabulary = {
            "Branch": {
                "source_pattern": r"\bbranch(?:es)?\b",
                "canonical": "分支",
                "alternate_pattern": r"(?<!\{)\bbranch(?:es)?\b(?!\})",
                "reason": "Use the canonical branch term.",
            }
        }
        catalogs = {
            "classic": {
                "Current Branch": "目前 Branch",
                "Current branch is {branch}": "目前 {branch}",
                "All branches {branches}": "所有分支 {branches}",
            },
            "mobile": {},
            "web": {},
            "gpui": {},
        }

        issues = _validate_vocabulary(catalogs, vocabulary, [])

        self.assertEqual(len(issues), 1)
        self.assertIn("Current Branch", issues[0])

    def test_gpui_overrides_must_match_the_generated_settings_catalog(self):
        source = "Find command bindings."
        translation = "尋找指令的快捷鍵綁定。"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "ui.yml").write_text(
                f'"{source}":\n  en: "{source}"\n  zh-TW: "{translation}"\n',
                encoding="utf-8",
            )
            overrides_path = root / "settings_overrides.json"
            locale_root_patch = patch("zh_tw_wording_catalogs.GPUI_LOCALE_ROOT", root)
            overrides_path_patch = patch(
                "zh_tw_wording_catalogs.GPUI_SETTINGS_OVERRIDES", overrides_path
            )
            with locale_root_patch, overrides_path_patch:
                overrides_path.write_text(
                    json.dumps({source: {"zh-TW": translation}}, ensure_ascii=False),
                    encoding="utf-8",
                )
                self.assertEqual(_gpui_translations()[source], translation)

                outdated = json.dumps(
                    {source: {"zh-TW": "尋找命令的快捷鍵綁定。"}},
                    ensure_ascii=False,
                )
                overrides_path.write_text(outdated, encoding="utf-8")
                with self.assertRaises(CatalogError):
                    _gpui_translations()


if __name__ == "__main__":
    unittest.main()
