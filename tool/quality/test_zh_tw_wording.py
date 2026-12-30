import unittest

from zh_tw_wording import _baseline_issues
from zh_tw_wording_catalogs import (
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


if __name__ == "__main__":
    unittest.main()
