"""Unit tests for incremental_build_guard.py."""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

from incremental_build_guard import (
    _is_script_file,
    check_repo,
    scan_cargo_config,
    scan_cargo_toml,
    scan_script_text,
)


class IncrementalBuildGuardTest(unittest.TestCase):
    def test_cargo_toml_rejects_dev_test_and_inheriting_profiles_but_allows_release(self):
        self.assertEqual(
            scan_cargo_toml("Cargo.toml", "[profile.release]\nincremental = false\n[profile.bench]\nincremental = false\n"),
            [],
        )
        violations = scan_cargo_toml(
            "Cargo.toml",
            """
[profile.dev]
incremental = false

[profile.test]
incremental = false

[profile.fast-dev]
inherits = "dev"
incremental = false

[profile.dev.package.foo]
incremental = false
""",
        )
        self.assertEqual(len(violations), 4)

    def test_cargo_config_rejects_build_profile_env_and_rustflags(self):
        violations = scan_cargo_config(
            ".cargo/config.toml",
            """
[build]
incremental = false
rustflags = ["-C", "incremental=no"]

[env]
CARGO_INCREMENTAL = "0"
CARGO_PROFILE_DEV_INCREMENTAL = "false"

[profile.dev]
incremental = false
""",
        )
        self.assertEqual(len(violations), 5)

    def test_script_scanner_flags_disabling_patterns_and_ignores_comments(self):
        script = """
# CARGO_INCREMENTAL=0
$env:CARGO_INCREMENTAL='0'
export CARGO_PROFILE_TEST_INCREMENTAL=false
cargo rustc -- -C incremental=no
cargo build --no-incremental
$cfg = "incremental = false"
$legacy = "[build]`nincremental = false`n"
env['CARGO_INCREMENTAL'] = '0'
[Environment]::SetEnvironmentVariable('CARGO_INCREMENTAL','0')
cmd.env("CARGO_INCREMENTAL", "0")
env["CARGO_PROFILE_DEV_INCREMENTAL"] = "false"
"""
        violations = scan_script_text("tool/build.ps1", script)
        self.assertEqual(len(violations), 10)

    def test_script_scope_covers_root_packages_lib_rust_builder_cmake_and_gradle(self):
        for rel in (
            "build.ps1",
            "lib/helper.dart",
            "packages/alera_management/tool/check.dart",
            "rust_builder/android/build.gradle",
            "rust_builder/windows/CMakeLists.txt",
            "rust_builder/windows/extra.cmake",
            "mobile/android/app/build.gradle.kts",
        ):
            self.assertTrue(_is_script_file(rel), rel)
        self.assertFalse(_is_script_file("docs/guide.md"))

    def test_check_repo_enforces_exceptions_max_matches_and_stale_entries(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / ".cargo").mkdir()
            (root / "tool").mkdir()
            (root / ".cargo" / "config.toml").write_text("[profile.dev]\nincremental = true\n", encoding="utf-8")
            (root / "tool" / "ci.sh").write_text("export CARGO_INCREMENTAL=0\n", encoding="utf-8")
            exc_path = root / "exceptions.json"
            exc_path.write_text(
                json.dumps(
                    {
                        "exceptions": [
                            {
                                "path": "tool/ci.sh",
                                "kind": "ci",
                                "pattern": "CARGO_INCREMENTAL=0",
                                "reason": "CI sccache",
                                "max_matches": 1,
                            }
                        ]
                    }
                ),
                encoding="utf-8",
            )
            code, failures, excepted, errors = check_repo(root, exc_path)
            self.assertEqual((code, failures, errors), (0, [], []))
            self.assertEqual(len(excepted), 1)

            # Second violation in the same file exceeds max_matches.
            (root / "tool" / "ci.sh").write_text("export CARGO_INCREMENTAL=0\nexport CARGO_INCREMENTAL=0\n", encoding="utf-8")
            code, failures, _, errors = check_repo(root, exc_path)
            self.assertEqual(code, 1)
            self.assertEqual(len(failures), 1)

            # Removing the match makes the exception stale and fails.
            (root / "tool" / "ci.sh").write_text("echo ok\n", encoding="utf-8")
            code, _, _, errors = check_repo(root, exc_path)
            self.assertEqual(code, 1)
            self.assertTrue(any("Stale exception" in e for e in errors))

    def test_check_env_opt_in(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            exc_path = root / "exceptions.json"
            exc_path.write_text('{"exceptions": []}', encoding="utf-8")
            code, failures, _, errors = check_repo(root, exc_path, check_env=True, env={"CARGO_INCREMENTAL": "0"})
            self.assertEqual(code, 1)
            self.assertEqual(errors, [])
            self.assertEqual(len(failures), 1)


if __name__ == "__main__":
    unittest.main()
