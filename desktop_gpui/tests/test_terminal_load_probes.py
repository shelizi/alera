"""Pure, non-Host regression tests for isolated Native Terminal load probes."""

import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from native_terminal_visible_activity_probe import changed_pixels, pane_content_crops
from native_terminal_visual_latency_probe import percentile, is_native_fixture_executable
from native_ghostty_input_probe import exact_fixture_ack, wait_native_ime_event, ime_callback_counts, send_zhuyin_scan, marker_band_point, latest_tsf_profile, ime_shape_counts, native_message_counts
from native_ghostty_dual_input_probe import BANDS, band_points, fixture_ack, verify_ack, fixture_script, fixture_color_evidence, painted_fixture_geometry
from native_win32_ime_baseline import (
    GUID, Profile, provider as native_edit_provider, text_shape as native_edit_text_shape,
    validate_profile_abi, owned_focus_state, gpui_pump_flags,
)
from native_gpui_ime_smoke import parse_state as parse_standalone_ime_state, CONTEXT as TSF_CONTEXT_PATTERN
from terminal_stream_isolated_smoke import (
    SmokeError,
    PacedLoadEvidence,
    return_from_unicode_shell,
    validate_native_engine_preference,
    seed_native_engine_preference,
    replace_isolated_engine_preference,
    verify_engine_restart_workers,
    RestartDiagnosticLog,
    native_visible_cursors_from_diagnostic,
    native_primary_cursor_from_diagnostic,
    paced_load_command,
    real_tui_less_command,
    real_tui_read_after_cursor,
    real_tui_fixture_paths,
    real_tui_row_marker,
    real_tui_shell_prompt_in_delta,
    validate_real_tui_target,
    wait_ghostty_primary,
    fixture_bootstrap_timeouts,
    validate_native_focus_mode,
    validate_native_zhuyin_image,
    prepare_native_preview_state,
    parse_ghostty_dual_projection,
    dual_projection_ready,
    ghostty_dual_samples,
    dual_shell_marker_command,
    wait_dual_shell_marker,
)


class IsolatedTerminalLoadProbeTests(unittest.TestCase):
    def test_dual_painted_focus_requires_both_clipped_draws_and_matching_dpi(self):
        first = "GPUI_GHOSTTY_DUAL_INPUT_PAINT bg=11e789 selected=0 visible=1 background_draw=1 x=321.5 y=703.65 scale=1.25"
        second = "GPUI_GHOSTTY_DUAL_INPUT_PAINT bg=e54fad selected=0 visible=1 background_draw=1 x=608.7 y=703.65 scale=1.25"
        log = first + "\n" + second
        self.assertEqual(painted_fixture_geometry(log, (0, 1), 120, (1500, 1000)),
                         {0: (402, 880), 1: (761, 880)})
        self.assertIsNone(painted_fixture_geometry(log, (0, 1), 96, (1500, 1000)))
        self.assertIsNone(painted_fixture_geometry(log, (0, 1), 120, (1500, 800)))
        for bad in (second.replace("visible=1", "visible=0"),
                    second.replace("background_draw=1", "background_draw=0"),
                    second.replace("selected=0", "selected=1"),
                    second.replace("608.7", "321.5"),
                    second.replace("608.7", "...")):
            self.assertIsNone(painted_fixture_geometry(first + "\n" + bad, (0, 1), 120, (1500, 1000)))
            self.assertIsNone(painted_fixture_geometry(log + "\n" + bad, (0, 1), 120, (1500, 1000)))

    def test_dual_input_host_color_requires_an_exact_sgr_control(self):
        raw = b"\x1b[0;48;2;17;231;137m" + b"M"*16 + b"\x1b[0m"
        self.assertEqual(fixture_color_evidence(raw, 0), (1, 1))
        self.assertEqual(fixture_color_evidence(raw, 1), (0, 1))
        self.assertEqual(fixture_color_evidence(b"48;2;17;231;137 MMMMMMMMMMMMMMMM", 0), (0, 1))
        self.assertEqual(fixture_color_evidence(b"\x1b[48;2;17;231;1370m", 0), (0, 0))

    def test_dual_input_pixel_bands_require_independent_ordered_compact_regions(self):
        import numpy as np
        frame = np.zeros((120, 560, 3), dtype=np.uint8)
        frame[20:38, 45:205] = BANDS[0][::-1]
        frame[50:68, 325:485] = BANDS[1][::-1]
        points = band_points(frame, (0, 1))
        self.assertIsNotNone(points)
        self.assertLess(points[0][0], points[1][0])
        self.assertEqual(band_points(frame, (0, 1, 2)), None)
        frame[50:68, 325:485] = 0
        frame[80:98, 40:200] = BANDS[1][::-1]
        self.assertIsNone(band_points(frame, (0, 1)))
        frame[80:98, 40:200] = 0
        frame[50:68, 325:485] = BANDS[1][::-1]
        frame[90:108, 40:200] = BANDS[0][::-1]
        self.assertIsNone(band_points(frame, (0, 1)))

    def test_dual_input_ack_is_exact_and_round_scoped(self):
        text = "k01234567"
        ack = fixture_ack(0, text)
        self.assertTrue(verify_ack(ack, 0, text))
        self.assertTrue(verify_ack(ack + "\r\n" + ack, 0, text))
        self.assertFalse(verify_ack(ack + "a", 0, text))
        self.assertFalse(verify_ack(ack + "\r\n" + fixture_ack(0, text + "x"), 0, text))
        self.assertFalse(verify_ack(fixture_ack(1, text), 0, text))
        self.assertFalse(verify_ack("DREADY0", 0, text))
        first = fixture_script((0, 2))
        second = fixture_script((1,))
        self.assertIn("DREADY0", first)
        self.assertIn("DREADY2", first)
        self.assertNotIn("DREADY1", first)
        self.assertNotIn("DREADY0", second)
        self.assertIn("DREADY1", second)
        self.assertNotIn(ack, first)
        with self.assertRaises(ValueError):
            fixture_script((2, 0))

    def test_restart_diagnostic_pipe_never_retains_disk_handle_after_close(self):
        import io
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "restart.log"
            log = RestartDiagnosticLog(path)
            first = io.BytesIO(b"first\nsecond\n")
            log.collect(first)
            self.assertTrue(first.closed)
            self.assertEqual(path.read_bytes(), b"first\nsecond\n")
            log.close()
            path.unlink()
            late = io.BytesIO(b"late descendant output\n")
            log.collect(late)
            self.assertTrue(late.closed)
            self.assertFalse(path.exists())

    def test_engine_restart_preserves_worker_identity_and_monotonic_cursors(self):
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            path = seed_native_engine_preference(Path(tmp), "ghostty")
            with self.assertRaises(SmokeError):
                replace_isolated_engine_preference(path, "alacritty", "ghostty")
            self.assertEqual(path.read_bytes(), b"ghostty\n")
            replace_isolated_engine_preference(path, "ghostty", "alacritty")
            self.assertEqual(path.read_bytes(), b"alacritty\n")
            self.assertFalse(path.with_suffix(".restart.tmp").exists())
        with tempfile.TemporaryDirectory() as tmp:
            path = seed_native_engine_preference(Path(tmp), "automatic")
            replace_isolated_engine_preference(path, "automatic", "ghostty")
            self.assertEqual(path.read_bytes(), b"ghostty\n")
        before = {"first": ((11, 12), 25), "second": ((21, 22), 50)}
        verify_engine_restart_workers(before, {"first": ((11, 12), 30), "second": ((21, 22), 50)})
        for after in (
            {"first": ((11, 12), 24), "second": ((21, 22), 50)},
            {"first": ((13, 12), 30), "second": ((21, 22), 50)},
            {"first": ((11, 14), 30), "second": ((21, 22), 50)},
            {"first": ((11, 12), 30)},
        ):
            with self.subTest(after=after), self.assertRaises(SmokeError):
                verify_engine_restart_workers(before, after)

    def test_saved_engine_gate_requires_matching_backend_and_never_overwrites(self):
        import tempfile
        app = Path("AleraNative.exe")
        self.assertIsNone(validate_native_engine_preference("ghostty", app, True, False, False))
        self.assertIsNone(validate_native_engine_preference("alacritty", app, False, False, True))
        self.assertIsNone(validate_native_engine_preference("automatic", app, True, True, False))
        self.assertIsNone(validate_native_engine_preference("automatic", app, False, False, True))
        for args in (
            ("alacritty", app, True, False, False),
            ("ghostty", app, False, False, True),
            ("ghostty", None, True, False, False),
            ("ghostty", app, True, True, False),
            ("automatic", app, True, False, False),
            ("unknown", app, True, False, False),
        ):
            with self.subTest(args=args):
                self.assertIsNotNone(validate_native_engine_preference(*args))
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            original = root / "native-settings-v1.json"
            original.write_bytes(b"legacy fixture")
            path = seed_native_engine_preference(root, "alacritty")
            self.assertEqual(path.name, "native-terminal-engine-v1.txt")
            self.assertEqual(path.read_bytes(), b"alacritty\n")
            with self.assertRaises(FileExistsError):
                seed_native_engine_preference(root, "ghostty")
            self.assertEqual(path.read_bytes(), b"alacritty\n")
            self.assertEqual(original.read_bytes(), b"legacy fixture")

    def test_dual_preview_layout_preserves_distinct_authenticated_host_identities(self):
        import json
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "workspace"
            root.mkdir()
            state = Path(tmp) / "state"
            terminal_path = prepare_native_preview_state(
                state, root, "first-session", "workspace-id", "first-tab",
                "second-session", "second-tab", split=True)
            terminals = json.loads(terminal_path.read_text(encoding="utf-8"))["layout"]
            workbench_path = state / terminal_path.name.replace("terminal-layout-", "workbench-layout-")
            layout = json.loads(workbench_path.read_text(encoding="utf-8"))
            self.assertEqual(layout["primary_hosts"], [terminals["tabs"][0]])
            self.assertEqual(layout["secondary_hosts"], [terminals["tabs"][1]])
            self.assertEqual(layout["primary_active_host"], terminals["tabs"][0])
            self.assertEqual(layout["secondary_active_host"], terminals["tabs"][1])
            self.assertNotEqual(layout["primary_active_host"]["handle"],
                                layout["secondary_active_host"]["handle"])
            self.assertTrue(layout["split_enabled"])

    def test_dual_projection_requires_both_fresh_native_frames_and_exact_marker_ownership(self):
        line = ("GPUI_GHOSTTY_DUAL primary=(100, true, true, 7, true, false, false) "
                "secondary=(120, true, true, 9, true, false, false)")
        sample = parse_ghostty_dual_projection(line)
        self.assertEqual(sample, ((100, 1, 1, 7, 1, 0, 0), (120, 1, 1, 9, 1, 0, 0)))
        self.assertTrue(dual_projection_ready(sample, min_cursors=(100, 120),
                                              after_frames=(6, 8), own_markers=True))
        self.assertFalse(dual_projection_ready(sample, min_cursors=(100, 121)))
        self.assertFalse(dual_projection_ready(sample, after_frames=(6, 9)))
        self.assertFalse(dual_projection_ready(sample, alternate=True))
        self.assertFalse(dual_projection_ready(sample[:1]))
        self.assertFalse(dual_projection_ready(sample, min_cursors=(100,)))
        for bad in ((120, 0, 1, 9, 1, 0, 0), (120, 1, 0, 9, 1, 0, 0),
                    (120, 1, 1, 0, 1, 0, 0), (120, 1, 1, 9, 0, 0, 0),
                    (120, 1, 1, 9, 1, 1, 0)):
            self.assertFalse(dual_projection_ready((sample[0], bad), own_markers=True))
        with self.assertRaises(SmokeError):
            parse_ghostty_dual_projection(line.split(" secondary=")[0])
        log = Mock()
        log.read_text.return_value = line + "\nGPUI_GHOSTTY_DUAL primary=("
        self.assertEqual(ghostty_dual_samples(log), [sample])
        log.read_text.return_value += "\n"
        with self.assertRaises(SmokeError):
            ghostty_dual_samples(log)

    def test_dual_shell_marker_is_bounded_and_not_present_in_echoed_input(self):
        for index in (0, 1):
            marker, command = dual_shell_marker_command("abc123abc123ab", index)
            self.assertIn(f"({index},1,{index})", command)
            self.assertNotIn(marker, command)
            self.assertTrue(marker.endswith(f"_P{index}"))
        with self.assertRaises(ValueError):
            dual_shell_marker_command("unsafe&marker", 0)

    def test_dual_shell_marker_requires_stable_return_prompt_and_contiguous_bounded_output(self):
        marker, command = dual_shell_marker_command("abc123abc123ab", 0)
        data = (command + "\r\n" + marker + "\r\nC:\\workspace>").encode()
        good = self.load_page(100, data)
        with patch("terminal_stream_isolated_smoke.checked_cli", return_value=good):
            self.assertEqual(wait_dual_shell_marker("cli", "profile", "handle", 100, marker),
                             100 + len(data))
        # ConPTY redraws may repeat a marker, but a returned prompt and
        # stable cursor must follow the last occurrence.
        redraw = data + marker.encode() + b"\r\nC:\\workspace>"
        with patch("terminal_stream_isolated_smoke.checked_cli", return_value=self.load_page(100, redraw)):
            self.assertEqual(wait_dual_shell_marker("cli", "profile", "handle", 100, marker),
                             100 + len(redraw))
        for state in (self.load_page(100, data, cursor=101),
                      self.load_page(100, data, truncated=True),
                      self.load_page(100, b"x" * 65536)):
            with patch("terminal_stream_isolated_smoke.checked_cli", return_value=state):
                with self.assertRaises(SmokeError):
                    wait_dual_shell_marker("cli", "profile", "handle", 100, marker)
        for pages in ([self.load_page(100, marker.encode())] * 2,
                      [self.load_page(100, data + marker.encode())] * 2,
                      [good, self.load_page(100, redraw)]):
            with patch("terminal_stream_isolated_smoke.checked_cli", side_effect=pages):
                with patch("terminal_stream_isolated_smoke.time.monotonic", side_effect=[0, 1, 2, 13]):
                    with patch("terminal_stream_isolated_smoke.time.sleep"):
                        with self.assertRaises(SmokeError):
                            wait_dual_shell_marker("cli", "profile", "handle", 100, marker)

    @staticmethod
    def load_page(offset, data, **overrides):
        import base64
        state = {"running": True, "baseCursor": 0, "cursor": offset,
                 "nextCursor": offset + len(data), "truncated": False,
                 "dataBase64": base64.b64encode(data).decode("ascii")}
        state.update(overrides)
        return state

    def test_paced_load_tracks_both_markers_across_contiguous_raw_pages(self):
        marker = "abc123abc123ab"
        probe = PacedLoadEvidence(100, marker, 1)
        end, command = paced_load_command(marker, 1, 10, style="ansi")
        self.assertNotIn(probe.begin.decode(), command)
        self.assertNotIn(end, command)
        for data in (command.encode(), probe.begin[:4], probe.begin[4:],
                     b"x" * 65_536, probe.end[:-3], probe.end[-3:]):
            probe.advance(self.load_page(probe.cursor, data))
        self.assertTrue(probe.started)
        self.assertTrue(probe.completed)
        self.assertGreater(probe.cursor - probe.initial_cursor, 65_536)
        self.assertLess(len(probe.suffix), len(probe.end) + 2)

    def test_paced_load_rejects_missing_or_rewound_bytes(self):
        for override in ({"cursor": 101}, {"cursor": 99}, {"truncated": True},
                         {"baseCursor": 101}, {"nextCursor": 99},
                         {"nextCursor": 100}, {"dataBase64": "??"},
                         {"running": False}, {"cursor": True}):
            with self.subTest(override=override):
                probe = PacedLoadEvidence(100, "abc123abc123ab", 0)
                with self.assertRaises(SmokeError):
                    probe.advance(self.load_page(100, b"x", **override))
                self.assertEqual(probe.cursor, 100)

    def test_paced_load_does_not_accept_completion_without_start_or_wrong_pty(self):
        probe = PacedLoadEvidence(100, "abc123abc123ab", 0)
        with self.assertRaises(SmokeError):
            probe.advance(self.load_page(100, probe.end))
        other = PacedLoadEvidence(100, "abc123abc123ab", 1)
        probe.advance(self.load_page(100, other.begin + other.end))
        self.assertFalse(probe.started)
        self.assertFalse(probe.completed)

    def test_unicode_gate_restores_original_cmd_with_fresh_marker(self):
        stream, identity = Mock(), {"sessionId": "owned-pty"}
        marker = "abc123abc123ab"
        with patch("terminal_stream_isolated_smoke.write_and_expect_host_output") as write:
            return_from_unicode_shell(stream, identity, marker, "workspace")
        first, second = write.call_args_list
        self.assertEqual(first.args, (stream, 66, identity, "exit\r", "workspace>"))
        self.assertEqual(second.args[:3], (stream, 67, identity))
        self.assertIn("for /L %i in", second.args[3])
        self.assertNotIn(second.args[4], second.args[3])
        self.assertEqual(second.args[4], f"UNICODE_SHELL_RETURN_{marker}_1")
        with self.assertRaises(ValueError):
            return_from_unicode_shell(stream, identity, marker, "unsafe&prompt")

    def test_release_marker_uses_an_actual_unique_colored_pixel(self):
        import numpy as np
        mask = np.zeros((120, 400), dtype=bool)
        mask[25:40, 50:200] = True
        mask[29:36, 105:145] = False
        point = marker_band_point(mask)
        self.assertIsNotNone(point)
        x, y = point
        self.assertTrue(mask[y, x])
        self.assertTrue(50 <= x < 200 and 25 <= y < 40)
        mask[25:40, 240:280] = True
        self.assertIsNone(marker_band_point(mask))
        self.assertIsNone(marker_band_point(np.zeros_like(mask)))

    def test_packaged_native_guard_requires_exact_owned_executable(self):
        debug = Path("fixture") / "alera-gpui-desktop.exe"
        release = Path("fixture") / "AleraNative.exe"
        installed = Path("installed") / "AleraNative.exe"
        self.assertTrue(is_native_fixture_executable(debug))
        self.assertTrue(is_native_fixture_executable(debug, debug))
        self.assertTrue(is_native_fixture_executable(release, release))
        self.assertFalse(is_native_fixture_executable(release))
        self.assertFalse(is_native_fixture_executable(installed, release))
        self.assertFalse(is_native_fixture_executable(debug, release))
        self.assertFalse(is_native_fixture_executable("notepad.exe", "notepad.exe"))

    def test_backend_acceptance_distinguishes_native_and_explicit_fallback(self):
        process = Mock()
        process.poll.return_value = None
        for native, frames in [(1, 7), (0, 0)]:
            log = Mock()
            log.read_text.return_value = (
                f"GPUI_GHOSTTY_DIAG cursor=100 native={native} ready=1 "
                f"frames={frames} marker=1 alternate=0\n"
            )
            with self.subTest(native=native):
                self.assertEqual(
                    wait_ghostty_primary(process, log, cursor=100, marker=True,
                                         expected_native=bool(native)),
                    (100, native, 1, frames, 1, 0),
                )

    def test_backend_acceptance_rejects_wrong_backend_and_stale_native_frames(self):
        process = Mock()
        process.poll.return_value = None
        for native, frames, expected in [(1, 7, False), (0, 0, True), (0, 7, False), (1, 0, True)]:
            log = Mock()
            log.read_text.return_value = (
                f"GPUI_GHOSTTY_DIAG cursor=100 native={native} ready=1 "
                f"frames={frames} marker=1 alternate=0\n"
            )
            with self.subTest(native=native, frames=frames, expected=expected):
                with patch("terminal_stream_isolated_smoke.time.monotonic", side_effect=[0, 1, 31]):
                    with patch("terminal_stream_isolated_smoke.time.sleep"):
                        with self.assertRaises(SmokeError):
                            wait_ghostty_primary(process, log, cursor=100,
                                                 marker=True, expected_native=expected)

    def test_backend_acceptance_rejects_stale_cursor_unready_or_absent_marker(self):
        process = Mock()
        process.poll.return_value = None
        for cursor, ready, marker in [(99, 1, 1), (100, 0, 1), (100, 1, 0)]:
            log = Mock()
            log.read_text.return_value = (
                f"GPUI_GHOSTTY_DIAG cursor={cursor} native=0 ready={ready} "
                f"frames=0 marker={marker} alternate=0\n"
            )
            with self.subTest(cursor=cursor, ready=ready, marker=marker):
                with patch("terminal_stream_isolated_smoke.time.monotonic", side_effect=[0, 1, 31]):
                    with patch("terminal_stream_isolated_smoke.time.sleep"):
                        with self.assertRaises(SmokeError):
                            wait_ghostty_primary(process, log, cursor=100,
                                                 marker=True, expected_native=False)

    def test_zhuyin_ack_rejects_duplicate_or_longer_candidate_text(self):
        import base64
        prefix = "GHOSTTY_ZHUYIN_"
        expected = prefix + base64.b64encode("\u4f60".encode()).decode()
        self.assertTrue(exact_fixture_ack(expected + "\r\n", expected))
        for value in ("\u4f60\u4f60", "\u310b\u3127\u4f60", "su3\u4f60", ""):
            actual = prefix + base64.b64encode(value.encode()).decode()
            with self.subTest(value=value):
                self.assertFalse(exact_fixture_ack(actual, expected))
        self.assertFalse(exact_fixture_ack(expected + "\r\n" + expected, expected))

    def test_native_ime_gate_requires_new_focused_terminal_callback(self):
        process = Mock()
        log = Mock()
        log.read_text.return_value = (
            "Alera GPUI TSF: input event=preedit terminal=true focused=true chars=1\n"
            "Alera GPUI TSF: input event=preedit terminal=true focused=false chars=1\n"
            "Alera GPUI TSF: input event=preedit terminal=false focused=true chars=1\n"
            "Alera GPUI TSF: input event=preedit terminal=true focused=true chars=0\n"
        )
        with patch("native_ghostty_input_probe.foreground_guard"):
            with patch("native_ghostty_input_probe.time.monotonic", side_effect=[0, 1, 6]):
                with patch("native_ghostty_input_probe.time.sleep"):
                    with self.assertRaises(RuntimeError):
                        wait_native_ime_event(process, Path("."), 1, log, 1, "preedit")
            log.read_text.return_value += "Alera GPUI TSF: input event=preedit terminal=true focused=true chars=2\n"
            self.assertEqual(wait_native_ime_event(process, Path("."), 1, log, 1, "preedit"), 5)

    def test_fixture_bootstrap_timeouts_preserve_regular_smoke_deadlines(self):
        self.assertEqual(fixture_bootstrap_timeouts(False), (25, 20))
        self.assertEqual(fixture_bootstrap_timeouts(True), (90, 90))
        self.assertEqual(fixture_bootstrap_timeouts(True, 120), (120, 120))
        self.assertEqual(fixture_bootstrap_timeouts(False, 5), (5, 20))

    def test_fixture_bootstrap_timeout_rejects_unbounded_override(self):
        for timeout in (0, 4, 121, 9999):
            with self.subTest(timeout=timeout):
                with self.assertRaises(ValueError):
                    fixture_bootstrap_timeouts(True, timeout)

    def test_ime_callback_diagnostics_do_not_treat_ordinary_commits_as_preedit(self):
        lines = [
            "Alera GPUI TSF: input event=commit terminal=true focused=true chars=1",
            "Alera GPUI TSF: input event=preedit terminal=true focused=false chars=2",
            "Alera GPUI TSF: input event=preedit terminal=false focused=true chars=2",
            "Alera GPUI TSF: input event=preedit terminal=true focused=true chars=0",
            "unrelated log or input text",
        ]
        self.assertEqual(ime_callback_counts(lines), {
            "focused_preedit": 0, "focused_commit": 1,
            "unfocused_terminal": 1, "other_input": 1, "empty": 1,
        })

    def test_profile_diagnostic_distinguishes_providers_without_copying_input(self):
        microsoft = "Alera GPUI TSF: profile phase=commit provider=microsoft-bopomofo langid=0404 active=true native=true"
        asus = microsoft.replace("microsoft-bopomofo", "asus-bopomofo")
        weasel = microsoft.replace("microsoft-bopomofo", "weasel")
        for profile in (microsoft, asus, weasel):
            self.assertEqual(latest_tsf_profile([profile, "secret arbitrary text"]), profile)
        self.assertEqual(latest_tsf_profile([microsoft, asus]), asus)
        self.assertEqual(latest_tsf_profile([microsoft + " arbitrary input"]), "TSF profile unavailable (no fresh diagnostic)")
        self.assertEqual(latest_tsf_profile([microsoft, "Alera GPUI TSF: profile phase=preedit unavailable=focus-changed"]), "Alera GPUI TSF: profile phase=preedit unavailable=focus-changed")

    def test_ime_shapes_count_only_bounded_metadata(self):
        lines = [
            "Alera GPUI TSF: terminal shape event=commit class=ascii",
            "Alera GPUI TSF: terminal shape event=commit class=ascii",
            "Alera GPUI TSF: terminal shape event=preedit class=bopomofo",
            "Alera GPUI TSF: terminal shape event=commit class=han",
            "Alera GPUI TSF: terminal shape event=commit class=secret",
            "Alera GPUI TSF: terminal shape event=commit class=han extra",
            "unrelated input text",
        ]
        self.assertEqual(ime_shape_counts(lines), {
            "commit_ascii": 2, "preedit_bopomofo": 1, "commit_han": 1,
        })

    def test_native_message_counts_accept_only_bounded_categories(self):
        lines = [
            "Alera GPUI TSF: native-message class=char-ascii",
            "Alera GPUI TSF: native-message class=char-ascii",
            "Alera GPUI TSF: native-message class=ime-composition-preedit",
            "Alera GPUI TSF: native-message class=keydown-process",
            "Alera GPUI TSF: native-message class=char-ascii secret",
            "Alera GPUI TSF: native-message class=arbitrary",
        ]
        self.assertEqual(native_message_counts(lines), {
            "char-ascii": 2, "ime-composition-preedit": 1, "keydown-process": 1,
        })

    def test_native_edit_focus_checks_numeric_ownership_not_return_type(self):
        gui, processes, api = Mock(), Mock(), Mock()
        gui.IsWindow.return_value = True
        gui.GetForegroundWindow.return_value = 1
        gui.GetFocus.return_value = 2
        processes.GetWindowThreadProcessId.side_effect = lambda hwnd: [4, 8]
        api.GetCurrentThreadId.return_value = 4
        self.assertEqual(owned_focus_state(1, 2, gui, processes, api, 8), "ready")
        gui.GetFocus.return_value = 1
        self.assertEqual(owned_focus_state(1, 2, gui, processes, api, 8), "edit-not-focused")
        gui.GetForegroundWindow.return_value = 9
        self.assertEqual(owned_focus_state(1, 2, gui, processes, api, 8), "foreground-lost")
        self.assertEqual(owned_focus_state(1, 2, gui, processes, api, 9), "process-owner-mismatch")
        api.GetCurrentThreadId.return_value = 7
        self.assertEqual(owned_focus_state(1, 2, gui, processes, api, 8), "thread-owner-mismatch")

    def test_native_zhuyin_requires_one_explicit_exact_focus_mode(self):
        self.assertIsNone(validate_native_focus_mode(True, True, False, True, False))
        self.assertIsNone(validate_native_focus_mode(True, True, False, False, True))
        for args in (
            (True, True, False, False, False),
            (True, True, False, True, True),
            (True, True, True, False, True),
            (True, True, True, True, False),
            (False, True, False, False, True),
            (False, False, False, True, False),
        ):
            self.assertIsNotNone(validate_native_focus_mode(*args))

    def test_standalone_ime_state_accepts_only_bounded_metadata(self):
        self.assertEqual(parse_standalone_ime_state(
            "GPUI_IME_STATE marked=true class=bopomofo chars=2 exact=false"),
            (True, "bopomofo", 2, False))
        self.assertEqual(parse_standalone_ime_state(
            "GPUI_IME_STATE marked=false class=han chars=1 exact=true"),
            (False, "han", 1, True))
        for invalid in (
            "GPUI_IME_STATE marked=false class=han chars=1 exact=true raw=secret",
            "GPUI_IME_STATE marked=false class=secret chars=1 exact=true",
            "GPUI_IME_STATE marked=false class=han chars=10000 exact=true",
        ):
            self.assertIsNone(parse_standalone_ime_state(invalid))

    def test_real_zhuyin_release_gate_uses_shipped_image_identity(self):
        self.assertIsNone(validate_native_zhuyin_image(True, Path("AleraNative.exe")))
        self.assertIsNone(validate_native_zhuyin_image(True, Path("ALERANATIVE.EXE")))
        self.assertIsNone(validate_native_zhuyin_image(False, Path("alera-gpui-desktop.exe")))
        for candidate in (None, Path("alera-gpui-desktop.exe"), Path("native_ime_smoke.exe")):
            self.assertIn("AleraNative.exe", validate_native_zhuyin_image(True, candidate))

    def test_tsf_context_diagnostic_accepts_only_fixed_metadata(self):
        line = ("Alera GPUI TSF: context manager=true thread_focus=yes "
                "document=true context=true view=owned readonly=no transitory=yes")
        self.assertIsNotNone(TSF_CONTEXT_PATTERN.fullmatch(line))
        for invalid in (line + " text=private",
                        line.replace("view=owned", "view=123456"),
                        line.replace("thread_focus=yes", "thread_focus=1")):
            self.assertIsNone(TSF_CONTEXT_PATTERN.fullmatch(invalid))

    def test_gpui_native_pump_retains_unfiltered_queue_drain(self):
        paint, input_only, all_messages = gpui_pump_flags()
        self.assertEqual(paint, 0x00200001)
        self.assertEqual(input_only, 0x1c070001)
        self.assertEqual(all_messages, 1)

    def test_physical_marker_hit_refuses_unowned_or_unaware_target(self):
        import ctypes
        import os
        import sys
        from native_ghostty_input_probe import click_band
        if os.name != "nt":
            self.skipTest("Windows ctypes ABI")
        for awareness, hit in ((2, 9), (1, 7), (2, 0)):
            with self.subTest(awareness=awareness, hit=hit):
                user = Mock()
                user.GetAwarenessFromDpiAwarenessContext.return_value = awareness
                user.GetThreadDpiAwarenessContext.return_value = 1
                user.WindowFromPhysicalPoint.return_value = hit
                gui, processes = Mock(), Mock()
                gui.WindowFromPoint.return_value = 7
                processes.GetWindowThreadProcessId.return_value = (3, 42)
                process = Mock(pid=42)
                with patch.dict(sys.modules, {"win32gui": gui, "win32process": processes}), \
                     patch.object(ctypes, "windll", Mock(user32=user)), \
                     patch("native_ghostty_input_probe.foreground_guard"), \
                     patch("native_ghostty_input_probe.physical_rect", return_value=(0, 0, 800, 600)):
                    with self.assertRaisesRegex(RuntimeError, "unconfirmed physical target"):
                        click_band(process, Path("."), 7, (200, 100))
                user.SetPhysicalCursorPos.assert_not_called()
                user.SendInput.assert_not_called()

    def test_native_edit_baseline_classifies_only_text_shape(self):
        for value, expected in (("", "empty"), ("su", "ascii"),
                                ("\u310b\u3127\u02c7", "bopomofo"),
                                ("\u4f60", "han"), ("a\u4f60", "other")):
            self.assertEqual(native_edit_text_shape(value), expected)

    def test_native_edit_baseline_uses_exact_windows_profile_layout(self):
        import os
        if os.name != "nt":
            self.skipTest("Windows native GUID and pointer ABI")
        validate_profile_abi()
        profile = Profile()
        profile.type = 1
        profile.langid = 0x0404
        profile.clsid = GUID.parse("d9012138-88bf-46f4-b599-e69d8ba2fed6")
        profile.profile = GUID.parse("2939307a-285f-47f9-b909-8089df8a7fdd")
        self.assertEqual(native_edit_provider(profile), "asus-bopomofo")
        profile.profile = GUID.parse("b2f9c502-1742-11d4-9790-0080c882687e")
        self.assertEqual(native_edit_provider(profile), "other-taiwan-tip")
        profile.type = 2
        self.assertEqual(native_edit_provider(profile), "keyboard-layout")

    def test_zhuyin_uses_physical_scan_codes_not_virtual_key_or_unicode(self):
        process = Mock()
        workspace = Path(".")
        with patch("native_ghostty_input_probe.send_key_pair") as send:
            for key, scan in (("s", 0x1f), ("u", 0x16), ("3", 0x04),
                              ("escape", 0x01), ("enter", 0x1c)):
                send_zhuyin_scan(process, workspace, 1, key)
                send.assert_called_with(process, workspace, 1, scan=scan, flags=8)

    def test_ime_desktop_probe_requires_both_cursor_apis_without_moving_cursor(self):
        import ctypes
        from ctypes import wintypes
        from terminal_stream_isolated_smoke import probe_windows_interactive_desktop

        class Point(ctypes.Structure):
            _fields_ = [("x", wintypes.LONG), ("y", wintypes.LONG)]

        class Desktop:
            def __init__(self, blocked=None):
                self.blocked = blocked
                self.calls = []

            def GetCursorPos(self, out):
                position = ctypes.cast(out, ctypes.POINTER(Point)).contents
                position.x, position.y = 123, 456
                return 1

            def GetPhysicalCursorPos(self, out):
                position = ctypes.cast(out, ctypes.POINTER(Point)).contents
                position.x, position.y = 246, 912
                return 1

            def SetCursorPos(self, x, y):
                self.calls.append(("logical", x, y))
                return int(self.blocked != "logical")

            def SetPhysicalCursorPos(self, x, y):
                self.calls.append(("physical", x, y))
                return int(self.blocked != "physical")

        healthy = Desktop()
        available, detail = probe_windows_interactive_desktop(os_name="nt", user32=healthy)
        self.assertTrue(available, detail)
        self.assertEqual(healthy.calls, [("logical", 123, 456), ("physical", 246, 912)])

        blocked = Desktop(blocked="physical")
        available, detail = probe_windows_interactive_desktop(os_name="nt", user32=blocked)
        self.assertFalse(available)
        self.assertIn("SetPhysicalCursorPos failed", detail)
        self.assertEqual(blocked.calls, [("logical", 123, 456), ("physical", 246, 912)])

        blocked = Desktop(blocked="logical")
        available, detail = probe_windows_interactive_desktop(os_name="nt", user32=blocked)
        self.assertFalse(available)
        self.assertIn("SetCursorPos failed", detail)
        self.assertEqual(blocked.calls, [("logical", 123, 456)])

    def test_ime_desktop_probe_refuses_non_windows(self):
        from terminal_stream_isolated_smoke import probe_windows_interactive_desktop

        available, detail = probe_windows_interactive_desktop(os_name="posix")
        self.assertFalse(available)
        self.assertIn("Windows", detail)

    def test_echoed_command_cannot_contain_completion_marker_in_either_style(self):
        for style in ("plain", "ansi"):
            for pane in (0, 1):
                with self.subTest(style=style, pane=pane):
                    marker, command = paced_load_command("test1abc", pane, 30, style)
                    self.assertEqual(marker, f"LOAD_DONE_test1abc_{pane}")
                    self.assertNotIn(marker, command)
                    self.assertIn("-lt 30", command)
                    self.assertIn("'LOAD_'+'DONE_test1abc_", command)

    def test_ansi_tui_uses_alternate_screen_cursor_color_and_restore(self):
        _, command = paced_load_command("test1abc", 1, 30, "ansi")
        for token in ("[?1049h", "[?1049l", "[?25l", "[?25h", "[3", "[K"):
            with self.subTest(token=token):
                self.assertIn(token, command)

    def test_unknown_workload_style_is_refused(self):
        with self.assertRaises(ValueError):
            paced_load_command("test1abc", 0, 30, "unexpected")

    def test_two_visible_stream_cursors_require_two_live_subscriptions(self):
        good = (
            "GPUI_STREAM_DIAG clock=99 stream=true updates=0 bytes=0 q=0 "
            "active=2 pending=0 tabs=[(111116, true), (323849, true)]"
        )
        self.assertEqual(native_visible_cursors_from_diagnostic(good, 2), [111116, 323849])
        with self.assertRaises(SmokeError):
            native_visible_cursors_from_diagnostic(good.replace("active=2", "active=1"), 2)
        with self.assertRaises(SmokeError):
            native_visible_cursors_from_diagnostic(good.replace("323849, true", "323849, false"), 2)

    def test_real_tui_accepts_one_visible_pane_and_background_tab(self):
        line = (
            "GPUI_STREAM_DIAG clock=99 stream=true updates=0 bytes=0 q=0 "
            "active=1 pending=0 tabs=[(7630, true), (0, true)]"
        )
        self.assertEqual(native_primary_cursor_from_diagnostic(line), 7630)
        for broken in (
            line.replace("active=1", "active=0"),
            line.replace("(7630, true)", "(7630, false)"),
            line.replace("tabs=[(7630, true), (0, true)]", "tabs=[]"),
        ):
            with self.subTest(broken=broken), self.assertRaises(SmokeError):
                native_primary_cursor_from_diagnostic(broken)

    def test_ghostty_visible_gate_rejects_fallback_stale_cursor_and_unrendered_grid(self):
        from unittest.mock import Mock
        from terminal_stream_isolated_smoke import wait_ghostty_primary

        process = Mock()
        process.poll.return_value = None
        path = Mock()
        good = ("GPUI_GHOSTTY_DIAG cursor=800 native=1 ready=1 "
                "frames=3 marker=1 alternate=0")
        path.read_text.return_value = good
        self.assertEqual(wait_ghostty_primary(process, path, cursor=800, marker=True),
                         (800, 1, 1, 3, 1, 0))
        for bad in (
            good.replace("native=1", "native=0"),
            good.replace("ready=1", "ready=0"),
            good.replace("frames=3", "frames=0"),
            good.replace("cursor=800", "cursor=799"),
            good.replace("marker=1", "marker=0"),
            good + "\n" + good.replace("native=1", "native=0"),
        ):
            with self.subTest(bad=bad), patch(
                    "terminal_stream_isolated_smoke.time.monotonic",
                    side_effect=[0, 0, 1]), patch(
                    "terminal_stream_isolated_smoke.time.sleep"):
                path.read_text.return_value = bad
                with self.assertRaises(SmokeError):
                    wait_ghostty_primary(process, path, cursor=800,
                                         marker=True, timeout=0.5)

    def test_windows_input_ack_rejects_duplicate_or_partial_commit(self):
        from native_ghostty_input_probe import exact_fixture_ack
        good = "GHOSTTY_UNICODE_5Lit5paH"
        self.assertTrue(exact_fixture_ack("\x1b[0m" + good + "\r\n", good))
        self.assertFalse(exact_fixture_ack(good + "5Lit5paH\r\n", good))
        self.assertFalse(exact_fixture_ack(good + "\r\n" + good, good))
        self.assertFalse(exact_fixture_ack(good[:-1], good))
        self.assertFalse(exact_fixture_ack("GHOSTTY_ASCII_wrong", good))

    def test_windows_input_packet_uses_native_union_alignment(self):
        import ctypes
        import os
        if os.name != "nt":
            self.skipTest("Win32 ABI only")
        from native_ghostty_input_probe import input_packet
        p = input_packet(scan=0x4e2d, flags=4)
        self.assertEqual(ctypes.sizeof(p), 40 if ctypes.sizeof(ctypes.c_void_p) == 8 else 28)
        self.assertEqual(p.type, 1)
        self.assertEqual(p.value.key.scan, 0x4e2d)
        self.assertEqual(p.value.key.flags, 4)

    def test_two_pane_pixel_crops_do_not_overlap(self):
        primary, secondary = pane_content_crops((700, 200, 2400, 1600))
        self.assertLessEqual(primary["left"] + primary["width"], secondary["left"])
        self.assertGreater(primary["width"], 0)
        self.assertGreater(secondary["height"], 0)

    def test_visible_change_requires_real_pixel_difference(self):
        import numpy as np

        before = np.zeros((30, 30, 3), dtype=np.uint8)
        self.assertEqual(changed_pixels(before, before), 0)
        after = np.full((30, 30, 3), 255, dtype=np.uint8)
        self.assertEqual(changed_pixels(before, after), 900)

    def test_latency_percentiles_interpolate_without_out_of_range(self):
        self.assertEqual(percentile([4, 1, 3, 2], 0.5), 2.5)
        self.assertAlmostEqual(percentile([4, 1, 3, 2], 0.95), 3.85)

    def test_real_tui_uses_read_only_pager_with_quoted_isolated_file(self):
        pager = Path(r"C:\Program Files\Git\usr\bin\less.exe")
        document = Path(r"C:\temp\isolated gui\input.txt")
        command = real_tui_less_command(pager, document)
        self.assertEqual(
            command,
            r'"C:\Program Files\Git\usr\bin\less.exe" -R -- "C:\temp\isolated gui\input.txt"',
        )
        self.assertNotIn("REAL_TUI_ROW_240", command)

    def test_real_tui_redraw_reads_only_output_after_previous_cursor(self):
        reply = {"running": True, "nextCursor": 810, "text": "NEW_SCREEN_ROW"}
        with patch("terminal_stream_isolated_smoke.checked_cli",
                   return_value=reply) as cli:
            actual = real_tui_read_after_cursor("isolated.exe", "runtime", "pty-id", 502)
        self.assertIs(actual, reply)
        args = cli.call_args.args
        self.assertEqual(args[args.index("--cursor") + 1], "502")
        self.assertEqual(args[args.index("--handle") + 1], "pty-id")
        self.assertNotIn("--start", args)
        with self.assertRaises(ValueError):
            real_tui_read_after_cursor("isolated.exe", "runtime", "pty-id", -1)

    def test_real_tui_shell_ready_requires_new_shell_prompt_not_pager_escape(self):
        self.assertTrue(real_tui_shell_prompt_in_delta(
            "\x1b[?1049l\r\nC:\\temp\\workspace>", "workspace",
        ))
        self.assertFalse(real_tui_shell_prompt_in_delta(
            "\x1b[?1049l\r\nREAL_TUI_123_0", "workspace",
        ))
        self.assertFalse(real_tui_shell_prompt_in_delta(
            "\x1b[?25h", "workspace",
        ))
        with self.assertRaises(ValueError):
            real_tui_shell_prompt_in_delta("workspace>", "bad/name")

    def test_dual_real_tui_row_markers_fit_narrow_pty_without_wrapping(self):
        marker = "abc123abc123ab"
        for pane in (0, 1):
            for row in (0, 239):
                token = real_tui_row_marker(marker, pane, row)
                self.assertLessEqual(len(token), 16)
                self.assertTrue(token.startswith(f"T{pane}_"))
                self.assertTrue(token.endswith(f"_{row:03d}"))
        self.assertNotEqual(real_tui_row_marker(marker, 0, 0),
                            real_tui_row_marker(marker, 1, 0))
        for args in ((marker, 2, 0), (marker, 0, -1),
                     (marker, 0, 240), ("bad&cmd", 0, 0)):
            with self.subTest(args=args), self.assertRaises(ValueError):
                real_tui_row_marker(*args)

    def test_dual_real_tui_fixtures_are_unique_and_scoped(self):
        root = Path(r"C:\temp\isolated-tui")
        document_a, completion_a = real_tui_fixture_paths(root, "abc123abc123ab", 0)
        document_b, completion_b = real_tui_fixture_paths(root, "abc123abc123ab", 1)
        self.assertNotEqual(document_a, document_b)
        self.assertNotEqual(completion_a, completion_b)
        self.assertEqual(document_a.parent, root)
        self.assertEqual(completion_b.parent, root)
        for pane in (-1, 2):
            with self.subTest(pane=pane), self.assertRaises(ValueError):
                real_tui_fixture_paths(root, "abc123abc123ab", pane)
        with self.assertRaises(ValueError):
            real_tui_fixture_paths(root, "abc&echo bad", 0)

    def test_dual_real_tui_requires_visual_split_gate_and_host_restart(self):
        validate_real_tui_target("primary", True, False, False)
        validate_real_tui_target("both", True, True, True)
        for options in (
            ("both", False, True, True),
            ("both", True, False, True),
            ("both", True, True, False),
            ("unexpected", True, True, True),
        ):
            with self.subTest(options=options), self.assertRaises(ValueError):
                validate_real_tui_target(*options)

    def test_real_tui_rejects_other_programs_and_shell_metacharacters(self):
        document = Path(r"C:\temp\isolated\input.txt")
        for pager in (
            Path(r"C:\Windows\System32\cmd.exe"),
            Path(r"C:\Program Files\Git\usr\bin\less.exe & echo unsafe"),
            Path("less.exe"),
        ):
            with self.subTest(pager=pager), self.assertRaises(ValueError):
                real_tui_less_command(pager, document)


if __name__ == "__main__":
    unittest.main()
