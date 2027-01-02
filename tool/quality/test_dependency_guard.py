"""Unit tests for dependency_guard.py (no network access)."""

from __future__ import annotations

import json
import subprocess
import tempfile
import unittest
from datetime import date, datetime, timezone
from pathlib import Path

from dependency_guard import (
    check_packages,
    diff_packages,
    run_guard,
)
from dependency_guard_lockfiles import (
    CRATES_IO_SOURCE,
    PUB_DEV_URL,
    LockedPackage,
    parse_bun_lock,
    parse_cargo_lock,
    parse_package_lock,
    parse_pnpm_lock,
    parse_pubspec_lock,
    parse_yarn_lock,
)
from dependency_guard_manifests import (
    collect_cargo_manifest_pins,
    collect_npm_manifest_pins,
    collect_pubspec_manifest_pins,
)
from dependency_guard_registry import (
    ExceptionEntry,
    RegistryLookupError,
    SameOriginRedirectHandler,
    load_exceptions,
    official_registry_url,
)

NOW = datetime(2027, 1, 2, 12, 0, 0, tzinfo=timezone.utc)


def _git(cwd: Path, *args: str) -> None:
    subprocess.run(
        ["git", *args],
        cwd=cwd,
        check=True,
        capture_output=True,
        text=True,
    )


def _init_repo(root: Path) -> None:
    _git(root, "init", "-b", "main")
    _git(root, "config", "user.email", "test@example.invalid")
    _git(root, "config", "user.name", "Test")


class DependencyGuardParserTest(unittest.TestCase):
    def test_parses_cargo_lock_and_diffs_multi_version_crates(self):
        base = f"""
version = 4

[[package]]
name = "local-app"
version = "1.0.0"

[[package]]
name = "svgtypes"
version = "0.16.1"
source = "{CRATES_IO_SOURCE}"
checksum = "aaa"
"""
        head = base + f"""
[[package]]
name = "local-app"
version = "1.1.0"

[[package]]
name = "svgtypes"
version = "0.15.3"
source = "{CRATES_IO_SOURCE}"
checksum = "bbb"
"""
        diffed = diff_packages(
            parse_cargo_lock("rust/Cargo.lock", base),
            parse_cargo_lock("rust/Cargo.lock", head),
        )
        self.assertEqual([(p.name, p.version) for p in diffed], [("svgtypes", "0.15.3")])

    def test_parses_pubspec_lock_and_skips_path_and_sdk(self):
        text = f"""
packages:
  alera_shared:
    dependency: "direct main"
    description:
      path: "../alera_shared"
      relative: true
    source: path
    version: "0.1.0"
  flutter:
    dependency: "direct main"
    description: flutter
    source: sdk
    version: "0.0.0"
  http:
    dependency: transitive
    description:
      name: http
      sha256: "abc123"
      url: "{PUB_DEV_URL}"
    source: hosted
    version: "1.6.0"
"""
        pkgs = parse_pubspec_lock("pubspec.lock", text)
        third_party = [p for p in pkgs if p.is_third_party]
        self.assertEqual(len(third_party), 1)
        self.assertEqual((third_party[0].name, third_party[0].version, third_party[0].checksum), ("http", "1.6.0", "abc123"))

    def test_parses_bun_lock_with_comments_and_trailing_commas(self):
        text = """
{
  // comment
  "lockfileVersion": 1,
  "packages": {
    "esbuild": ["esbuild@0.28.1", "", {}, "sha512-abc",],
    "@scope/pkg": ["@scope/pkg@1.2.3", "", {}, "sha512-def",],
    "aliased": ["aliased@npm:real-pkg@2.0.0", "", {}, "sha512-ghi",],
    "local": ["local@workspace:packages/local", "", {},],
  },
}
"""
        pkgs = parse_bun_lock("edge/bun.lock", text)
        third_party = [(p.name, p.version, p.checksum) for p in pkgs if p.is_third_party]
        self.assertEqual(
            third_party,
            [
                ("esbuild", "0.28.1", "sha512-abc"),
                ("@scope/pkg", "1.2.3", "sha512-def"),
                ("real-pkg", "2.0.0", "sha512-ghi"),
            ],
        )

    def test_parses_package_lock_yarn_lock_and_pnpm_lock(self):
        pkg_lock = json.dumps(
            {
                "lockfileVersion": 3,
                "packages": {
                    "": {"name": "app"},
                    "node_modules/chalk": {
                        "version": "5.3.0",
                        "resolved": "https://registry.npmjs.org/chalk/-/chalk-5.3.0.tgz",
                        "integrity": "sha512-xyz",
                    },
                },
            }
        )
        self.assertEqual(
            [(p.name, p.version, p.checksum) for p in parse_package_lock("package-lock.json", pkg_lock)],
            [("chalk", "5.3.0", "sha512-xyz")],
        )

        yarn_lock = """
"chalk@^5.3.0":
  version "5.3.0"
  resolved "https://registry.npmjs.org/chalk/-/chalk-5.3.0.tgz"
  integrity sha512-yarn
"""
        self.assertEqual(
            [(p.name, p.version, p.checksum) for p in parse_yarn_lock("yarn.lock", yarn_lock)],
            [("chalk", "5.3.0", "sha512-yarn")],
        )

        pnpm_lock = """
lockfileVersion: '9.0'
packages:
  chalk@5.3.0:
    resolution: {integrity: sha512-pnpm}
"""
        self.assertEqual(
            [(p.name, p.version, p.checksum) for p in parse_pnpm_lock("pnpm-lock.yaml", pnpm_lock)],
            [("chalk", "5.3.0", "sha512-pnpm")],
        )

    def test_manifest_exact_pin_checks(self):
        cargo_files = {
            "rust/Cargo.toml": '[workspace]\nmembers = ["app"]\n',
            "rust/app/Cargo.toml": (
                '[dependencies]\n'
                'exact_ok = "=1.2.3"\n'
                'caret_bad = "1.2.3"\n'
                'alias_bad = { package = "real", version = "^1.0.0" }\n'
                'git_ok = { git = "https://example.com/a", rev = "' + ("a" * 40) + '" }\n'
                'git_bad = { git = "https://example.com/b", branch = "main" }\n'
            ),
        }
        cargo_pins = collect_cargo_manifest_pins("rust/Cargo.lock", cargo_files.get)
        self.assertTrue(cargo_pins["exact_ok"][0].is_exact)
        self.assertFalse(cargo_pins["caret_bad"][0].is_exact)
        self.assertFalse(cargo_pins["real"][0].is_exact)
        self.assertTrue(cargo_pins["git_ok"][0].is_exact)
        self.assertFalse(cargo_pins["git_bad"][0].is_exact)

        pub_files = {
            "pubspec.yaml": (
                "dependencies:\n"
                "  exact_ok: 1.2.3\n"
                "  caret_bad: ^1.2.3\n"
                "  local_pkg:\n"
                "    path: ../local\n"
                "  git_bad:\n"
                "    git:\n"
                "      url: https://example.com/repo.git\n"
                "      ref: main\n"
            )
        }
        pub_pins = collect_pubspec_manifest_pins("pubspec.lock", pub_files.get)
        self.assertTrue(pub_pins["exact_ok"][0].is_exact)
        self.assertFalse(pub_pins["caret_bad"][0].is_exact)
        self.assertNotIn("local_pkg", pub_pins)
        self.assertFalse(pub_pins["git_bad"][0].is_exact)

        npm_files = {
            "edge/package.json": json.dumps(
                {
                    "dependencies": {"esbuild": "0.28.1", "zod": "^4.0.0"},
                    "devDependencies": {"local": "workspace:*"},
                }
            )
        }
        npm_pins = collect_npm_manifest_pins("edge/bun.lock", npm_files.get)
        self.assertTrue(npm_pins["esbuild"][0].is_exact)
        self.assertFalse(npm_pins["zod"][0].is_exact)
        self.assertNotIn("local", npm_pins)


class DependencyGuardPolicyTest(unittest.TestCase):
    def test_official_urls_only_send_name_and_version(self):
        self.assertEqual(
            official_registry_url("cargo", "usvg", "0.45.1"),
            ("crates.io", "https://crates.io/api/v1/crates/usvg/0.45.1"),
        )
        self.assertEqual(
            official_registry_url("pub", "flutter_svg", "2.3.0"),
            ("pub.dev", "https://pub.dev/api/packages/flutter_svg/versions/2.3.0"),
        )
        self.assertEqual(
            official_registry_url("npm", "@scope/pkg", "1.2.3"),
            ("registry.npmjs.org", "https://registry.npmjs.org/%40scope%2Fpkg"),
        )

    def test_age_check_boundaries_and_offline_failure(self):
        lock = f"""
version = 4

[[package]]
name = "old_crate"
version = "1.0.0"
source = "{CRATES_IO_SOURCE}"
checksum = "aaa"

[[package]]
name = "exact_30"
version = "1.0.0"
source = "{CRATES_IO_SOURCE}"
checksum = "bbb"

[[package]]
name = "too_new"
version = "1.0.0"
source = "{CRATES_IO_SOURCE}"
checksum = "ccc"
"""
        pkgs = parse_cargo_lock("rust/Cargo.lock", lock)
        seen_urls: list[str] = []

        def fake_fetch(host: str, url: str) -> dict:
            seen_urls.append(url)
            if "/old_crate/" in url:
                return {"version": {"created_at": "2026-10-01T00:00:00Z"}}
            if "/exact_30/" in url:
                return {"version": {"created_at": "2026-12-03T12:00:00Z"}}
            if "/too_new/" in url:
                return {"version": {"created_at": "2026-12-20T00:00:00Z"}}
            raise RegistryLookupError("not found")

        findings = check_packages(pkgs, {}, [], NOW, min_age_days=30, fetcher=fake_fetch)
        self.assertEqual(len(seen_urls), 3)
        by_name = {f.name: f for f in findings}
        self.assertEqual(by_name["old_crate"].status, "pass")
        self.assertEqual(by_name["exact_30"].status, "pass")
        self.assertEqual(by_name["too_new"].status, "fail")
        self.assertEqual(by_name["too_new"].rule, "age")

        offline_findings = check_packages(pkgs[:1], {}, [], NOW, offline=True)
        self.assertEqual(offline_findings[0].status, "fail")
        self.assertEqual(offline_findings[0].rule, "unverified")
        self.assertIn("無法確認", offline_findings[0].message)

    def test_error_and_non_official_registry_fail_as_unverified(self):
        pkgs = parse_cargo_lock(
            "rust/Cargo.lock",
            """
version = 4

[[package]]
name = "mirror_crate"
version = "1.0.0"
source = "registry+https://mirror.example.invalid/index"
checksum = "aaa"

[[package]]
name = "missing_crate"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "bbb"
""",
        )

        def fail_fetch(_host: str, _url: str) -> dict:
            raise RegistryLookupError("HTTP 404 from crates.io")

        findings = check_packages(pkgs, {}, [], NOW, fetcher=fail_fetch)
        self.assertTrue(all(f.status == "fail" and f.rule == "unverified" for f in findings))
        self.assertTrue(all("無法確認" in f.message for f in findings))

    def test_exceptions_validation_and_scope(self):
        with tempfile.TemporaryDirectory() as tmp:
            exc_file = Path(tmp) / "exceptions.json"
            exc_file.write_text(
                json.dumps(
                    {
                        "exceptions": [
                            {
                                "ecosystem": "cargo",
                                "name": "expired_crate",
                                "version": "1.0.0",
                                "reason": "stale",
                                "expires": "2026-12-31",
                                "allow": ["age"],
                            }
                        ]
                    }
                ),
                encoding="utf-8",
            )
            _, errors = load_exceptions(exc_file, date(2027, 1, 2))
            self.assertTrue(any("expired" in e for e in errors))

            exc_file.write_text(
                json.dumps(
                    {
                        "exceptions": [
                            {
                                "ecosystem": "cargo",
                                "name": "missing_reason",
                                "version": "1.0.0",
                                "reason": "",
                                "expires": "2027-02-01",
                                "allow": ["age"],
                            }
                        ]
                    }
                ),
                encoding="utf-8",
            )
            _, errors = load_exceptions(exc_file, date(2027, 1, 2))
            self.assertTrue(any("reason" in e for e in errors))

        pkg = parse_cargo_lock(
            "rust/Cargo.lock",
            f"""
version = 4

[[package]]
name = "new_crate"
version = "1.0.0"
source = "{CRATES_IO_SOURCE}"
checksum = "aaa"
""",
        )
        exc = ExceptionEntry(
            ecosystem="cargo",
            name="new_crate",
            version="1.0.0",
            reason="urgent security fix",
            expires=date(2027, 2, 1),
            allow=frozenset({"age"}),
        )
        findings = check_packages(
            pkg,
            {},
            [exc],
            NOW,
            fetcher=lambda _h, _u: {"version": {"created_at": "2026-12-30T00:00:00Z"}},
        )
        self.assertEqual(findings[0].status, "excepted")
        self.assertEqual(findings[0].rule, "age")

        # An age exception must NOT waive an unverified lookup.
        unverified_findings = check_packages(pkg, {}, [exc], NOW, offline=True)
        self.assertEqual(unverified_findings[0].status, "fail")
        self.assertEqual(unverified_findings[0].rule, "unverified")

    def test_end_to_end_repo_diff_ignores_unchanged_and_flags_new(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _init_repo(root)
            (root / "Cargo.toml").write_text(
                '[package]\nname = "demo"\nversion = "0.1.0"\n[dependencies]\nold_dep = "1.0.0"\n',
                encoding="utf-8",
            )
            base_lock = f"""
version = 4

[[package]]
name = "old_dep"
version = "1.0.0"
source = "{CRATES_IO_SOURCE}"
checksum = "aaa"
"""
            (root / "Cargo.lock").write_text(base_lock, encoding="utf-8")
            exc_path = root / "exceptions.json"
            exc_path.write_text('{"exceptions": []}', encoding="utf-8")
            _git(root, "add", ".")
            _git(root, "commit", "-m", "base")

            (root / "Cargo.toml").write_text(
                '[package]\nname = "demo"\nversion = "0.1.0"\n[dependencies]\nold_dep = "1.0.0"\nnew_dep = "=2.0.0"\n',
                encoding="utf-8",
            )
            (root / "Cargo.lock").write_text(
                base_lock
                + f"""
[[package]]
name = "new_dep"
version = "2.0.0"
source = "{CRATES_IO_SOURCE}"
checksum = "bbb"
""",
                encoding="utf-8",
            )

            called: list[str] = []

            def fake_fetch(_host: str, url: str) -> dict:
                called.append(url)
                return {"version": {"created_at": "2026-10-01T00:00:00Z"}}

            code, findings, errors = run_guard(
                repo_root=root,
                base_ref="main",
                head_ref="WORKTREE",
                exceptions_path=exc_path,
                now=NOW,
                fetcher=fake_fetch,
            )
            self.assertEqual(errors, [])
            self.assertEqual(code, 0)
            self.assertEqual(len(called), 1)
            self.assertIn("/new_dep/2.0.0", called[0])
            self.assertEqual([f.name for f in findings], ["new_dep"])

    def test_unpinned_lockfile_missing_checksum_future_date_and_redirect_guard(self):
        pkgs = [
            LockedPackage("npm", "package-lock.json", "range_pkg", "^1.2.3", "registry", "https://registry.npmjs.org", "sha512-x"),
            LockedPackage("cargo", "rust/Cargo.lock", "no_hash", "1.0.0", "registry", CRATES_IO_SOURCE, None),
            LockedPackage("cargo", "rust/Cargo.lock", "future_crate", "1.0.0", "registry", CRATES_IO_SOURCE, "aaa"),
        ]
        findings = check_packages(
            pkgs,
            {},
            [],
            NOW,
            fetcher=lambda _h, url: (
                {"time": {"^1.2.3": "2026-01-01T00:00:00Z"}}
                if "registry.npmjs.org" in url
                else {"version": {"created_at": "2027-02-01T00:00:00Z" if "future_crate" in url else "2026-01-01T00:00:00Z"}}
            ),
        )
        rules = {(f.name, f.rule, f.status) for f in findings}
        self.assertIn(("range_pkg", "unpinned", "fail"), rules)
        self.assertIn(("no_hash", "unpinned", "fail"), rules)
        self.assertIn(("future_crate", "age", "fail"), rules)

        handler = SameOriginRedirectHandler("crates.io")
        with self.assertRaises(RegistryLookupError):
            handler.redirect_request(None, None, 302, "Found", {}, "https://evil.example.invalid/x")

    def test_bun_lockb_change_fails_as_unverified(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _init_repo(root)
            exc_path = root / "exceptions.json"
            exc_path.write_text('{"exceptions": []}', encoding="utf-8")
            (root / "README.md").write_text("base\n", encoding="utf-8")
            _git(root, "add", ".")
            _git(root, "commit", "-m", "base")
            (root / "bun.lockb").write_bytes(b"\x00\x01")
            code, findings, errors = run_guard(root, "main", "WORKTREE", exc_path, now=NOW, offline=True)
            self.assertEqual(errors, [])
            self.assertEqual(code, 1)
            self.assertEqual(findings[0].rule, "unverified")
            self.assertIn("無法確認", findings[0].message)

    def test_changed_manifest_rejects_new_or_relaxed_ranges_but_allows_existing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _init_repo(root)
            exc_path = root / "exceptions.json"
            exc_path.write_text('{"exceptions": []}', encoding="utf-8")
            pkg_dir = root / "packages" / "helper"
            pkg_dir.mkdir(parents=True)
            pubspec = pkg_dir / "pubspec.yaml"
            pubspec.write_text(
                "name: helper\ndependencies:\n  existing_pkg: ^1.0.0\n  pinned_pkg: 2.0.0\n",
                encoding="utf-8",
            )
            cargo_toml = root / "Cargo.toml"
            cargo_toml.write_text(
                '[package]\nname = "demo"\nversion = "0.1.0"\n[dependencies]\nold_crate = "1.0.0"\n',
                encoding="utf-8",
            )
            package_json = root / "package.json"
            package_json.write_text(
                json.dumps({"name": "web", "dependencies": {"keep": "^1.0.0", "stay": "1.2.3"}}),
                encoding="utf-8",
            )
            _git(root, "add", ".")
            _git(root, "commit", "-m", "base")

            # Existing caret/bare specs stay untouched; only new/changed ones fail.
            pubspec.write_text(
                "name: helper\ndependencies:\n  existing_pkg: ^1.0.0\n  pinned_pkg: ^2.0.0\n  added_pkg: ^3.0.0\n",
                encoding="utf-8",
            )
            cargo_toml.write_text(
                '[package]\nname = "demo"\nversion = "0.1.0"\n[dependencies]\nold_crate = "1.0.0"\nnew_crate = "0.5.0"\n',
                encoding="utf-8",
            )
            package_json.write_text(
                json.dumps({"name": "web", "dependencies": {"keep": "^1.0.0", "stay": "^1.2.3"}}),
                encoding="utf-8",
            )

            code, findings, errors = run_guard(root, "main", "WORKTREE", exc_path, now=NOW, offline=True)
            self.assertEqual(errors, [])
            self.assertEqual(code, 1)
            flagged = {(f.ecosystem, f.name, f.rule) for f in findings if f.status == "fail"}
            self.assertEqual(
                flagged,
                {
                    ("pub", "pinned_pkg", "unpinned"),
                    ("pub", "added_pkg", "unpinned"),
                    ("cargo", "new_crate", "unpinned"),
                    ("npm", "stay", "unpinned"),
                },
            )

    def test_changed_manifest_allows_existing_unpinned_when_exact_dep_is_added(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            _init_repo(root)
            exc_path = root / "exceptions.json"
            exc_path.write_text('{"exceptions": []}', encoding="utf-8")
            pubspec = root / "packages" / "helper" / "pubspec.yaml"
            pubspec.parent.mkdir(parents=True)
            pubspec.write_text("name: helper\ndependencies:\n  legacy: ^1.0.0\n", encoding="utf-8")
            _git(root, "add", ".")
            _git(root, "commit", "-m", "base")

            pubspec.write_text(
                "name: helper\ndependencies:\n  legacy: ^1.0.0\n  fresh: 1.2.3\n",
                encoding="utf-8",
            )
            code, findings, errors = run_guard(root, "main", "WORKTREE", exc_path, now=NOW, offline=True)
            self.assertEqual((code, findings, errors), (0, [], []))


if __name__ == "__main__":
    unittest.main()
