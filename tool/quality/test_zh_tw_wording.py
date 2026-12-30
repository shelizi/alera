import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from zh_tw_wording import (
    _baseline_issues,
    _term_exceptions,
    _validate_term_exceptions,
    _validate_vocabulary,
    _vocabulary,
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
  'Multiline opening':
      [
    '多行開啟陣列',
    '多行开启数组',
    '複数行配列',
  ],
};
"""
        )

        self.assertEqual(catalog["Close Tab"][0], "關閉分頁")
        self.assertEqual(catalog["What's new"][0], "顯示 ] 但不結束清單")
        self.assertEqual(catalog["Multiline opening"][0], "多行開啟陣列")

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

    def test_git_vocabulary_rejects_mixed_terms_and_allows_context_exceptions(self):
        git_terms = (
            "Commit",
            "Push",
            "Pull",
            "Checkout",
            "Merge",
            "Rebase",
            "Stash",
            "Worktree",
            "Remote",
        )
        all_vocabulary = _vocabulary()
        vocabulary = {term: all_vocabulary[term] for term in git_terms}
        catalogs = {
            "classic": {
                "Commit": "提交",
                "Push": "推送",
                "Pull": "拉取",
                "Checkout Commit": "Checkout 此 Commit",
                "Merge Commit": "Merge Commit",
                "Rebase": "重定基底",
                "Rebased {0} onto {1}": "已將 {0} 變基到 {1}",
                "Stash description": "暫藏說明",
                "Worktree": "工作樹",
                "No remote": "Remote",
                "Pull Request": "提取請求",
                "All merge conflicts are resolved. Commit to complete the merge.": (
                    "所有合併衝突皆已解決。請提交以完成合併。"
                ),
                "Soft and Mixed reset preserve working files. Commit or stash changes before other integration operations.": (
                    "Soft 和 Mixed 重設會保留工作檔案。進行其他整合作業前，請先提交或暫存變更。"
                ),
                "Replay the current branch onto this exact commit. Commit IDs may change. Conflicts abort the rebase.": (
                    "將目前分支 Rebase 到這筆 Commit。Commit ID 可能變更；發生衝突時會中止 Rebase。"
                ),
                "Worktree has uncommitted or untracked files ({count}). Commit or discard them, then remove it again.": (
                    "Worktree 有 {count} 個未提交或未追蹤的檔案。請先提交或捨棄，再重新移除。"
                ),
                "This operation may rewrite local commit history. It does not push changes to a remote.": (
                    "此操作可能改寫本機 Commit 歷史，不會將變更推送至遠端。"
                ),
                "Only the parent index records this commit. Neither repository is checked out, committed, or pushed. Uncommitted submodule files are not included.": (
                    "僅上層索引會記錄此 Commit。兩個儲存庫均不會簽出、提交或推送。不包含尚未提交的子模組檔案。"
                ),
                "Commit, stash or discard the changes in this workspace first.": (
                    "請先提交、暫藏或捨棄這個工作區的變更。"
                ),
                "Worktree contains the running Runtime Host or its working directory": (
                    "此 Worktree 包含正在執行的 Host 或它的工作目錄"
                ),
                'Switch "{name}" from {from} to {to} in the same worktree? Existing terminals remain open and will use the changed working directory. Conflicting local changes are not overwritten.': (
                    "要在同一 Worktree 將「{name}」從 {from} 切換到 {to} 嗎？現有終端機會保持開啟並使用變更後的工作目錄。不會覆寫有衝突的本機變更。"
                ),
                "Remote {remote}": "遠端 {remote}",
            },
            "mobile": {},
            "web": {},
            "gpui": {},
        }

        issues = _validate_vocabulary(catalogs, vocabulary, _term_exceptions())

        self.assertEqual(len(issues), len(git_terms) + 1)
        for term in git_terms:
            self.assertTrue(any(f"for {term}," in issue for issue in issues))
        rebase_issues = [issue for issue in issues if "for Rebase," in issue]
        self.assertEqual(len(rebase_issues), 2)
        self.assertTrue(any("重定基底" in issue for issue in rebase_issues))
        self.assertTrue(any("變基" in issue for issue in rebase_issues))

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
