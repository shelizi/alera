import 'dart:collection';

import 'package:alera_mobile/src/features/terminal/domain/terminal_output_batcher.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_restore_parse_budget.dart';
import 'package:flutter/foundation.dart' show debugPrintSynchronously;
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('adaptive restore grows only on cheap saturated samples', () {
    final budget = TerminalRestoreParseBudget(maxChars: 64 * 1024);
    expect(budget.chars, 8192);
    budget.record(written: 10, elapsed: Duration.zero);
    expect(budget.chars, 8192);
    budget.record(written: 8191, elapsed: const Duration(milliseconds: 1));
    expect(budget.chars, 12288);
    for (var i = 0; i < 30; i++) {
      budget.record(written: budget.chars, elapsed: Duration.zero);
    }
    expect(budget.chars, 64 * 1024);
  });

  test('slow samples shrink proportionally and respect the lower limit', () {
    final budget = TerminalRestoreParseBudget(maxChars: 64 * 1024);
    budget.record(
      written: budget.chars,
      elapsed: const Duration(milliseconds: 16),
    );
    expect(budget.chars, 2048);
    budget.record(written: budget.chars, elapsed: const Duration(seconds: 1));
    expect(budget.chars, 1024);
    budget.record(written: 100, elapsed: const Duration(seconds: 1));
    expect(budget.chars, 1024);
    budget.record(
      written: budget.chars,
      elapsed: const Duration(milliseconds: 3),
    );
    expect(budget.chars, 1024);
  });

  test('small explicit maximum remains authoritative', () {
    final budget = TerminalRestoreParseBudget(maxChars: 3);
    budget.record(written: 3, elapsed: const Duration(seconds: 1));
    expect(budget.chars, 3);
    budget.record(written: 2, elapsed: Duration.zero);
    expect(budget.chars, 3);
  });

  // Use the actual pinned xterm parser, not a synthetic per-character delay.
  // The timing is diagnostic only: no flaky wall-clock CI assertion. Compare
  // final emulator state (including colors, alternate buffer and cursor)
  // against the old 64 Ki fixed-size replay for each workload.
  final workloads = <String, String>{
    'plain': List.generate(
      5000,
      (i) => 'line $i: build succeeded 0123456789\r\n',
    ).join(),
    'colored-unicode':
        ('\x1b[32mSUCCESS 中文😀\x1b[0m\t\x1b[31mwarning\x1b[0m\r\n') * 5000,
    'agent-tui':
        '\x1b[?1049h\x1b[?1002h\x1b[?25l'
        "${('\x1b[H\x1b[2J\x1b[1;32mWorking 中文😀\x1b[0m\r\n'
                '\x1b[10;5H\x1b[38;5;214mAgent is processing...\x1b[0m\x1b[K'
                '\x1b[20;1H\x1b[7m [ Continue ] \x1b[0m') * 1500}"
        '\x1b[?25h\x1b[?1002l',
  };
  for (final workload in workloads.entries) {
    test('real xterm replay parity and write timings: ${workload.key}', () {
      final history = workload.value;
      final warm = _runReplay(history, adaptive: false);
      warm.terminal.dispose();
      final fixed = _runReplay(history, adaptive: false);
      final adaptive = _runReplay(history, adaptive: true);
      try {
        expect(_state(adaptive.terminal), _state(fixed.terminal));
        expect(adaptive.written, history.length);
        expect(fixed.written, history.length);
        debugPrintSynchronously(
          'TERMINAL_REPLAY_BENCH ${workload.key} units=${history.length} '
          'fixed_frames=${fixed.times.length} fixed_max_us=${_max(fixed.times)} '
          'fixed_over8ms=${_slow(fixed.times)} fixed_total_us=${_sum(fixed.times)} '
          'adaptive_frames=${adaptive.times.length} adaptive_max_us=${_max(adaptive.times)} '
          'adaptive_over8ms=${_slow(adaptive.times)} adaptive_total_us=${_sum(adaptive.times)}',
        );
      } finally {
        fixed.terminal.dispose();
        adaptive.terminal.dispose();
      }
    });
  }
}

int _max(List<int> times) => times.reduce((a, b) => a > b ? a : b);
int _sum(List<int> times) => times.fold(0, (sum, time) => sum + time);
int _slow(List<int> times) => times.where((time) => time > 8000).length;

class _ReplayResult {
  const _ReplayResult(this.terminal, this.times, this.written);
  final Terminal terminal;
  final List<int> times;
  final int written;
}

_ReplayResult _runReplay(String history, {required bool adaptive}) {
  final terminal = Terminal(maxLines: 6000, preserveOrphanCombiningMarks: true);
  terminal.resize(100, 30);
  final frames = Queue<void Function()>();
  final times = <int>[];
  var written = 0;
  final batcher = TerminalOutputBatcher(
    write: (text) {
      final clock = Stopwatch()..start();
      terminal.write(text);
      clock.stop();
      times.add(clock.elapsedMicroseconds);
      written += text.length;
    },
    adaptiveRestoreBudget: adaptive,
    scheduleFrame: frames.add,
  );
  try {
    batcher.addSnapshot(history);
    while (frames.isNotEmpty) {
      frames.removeFirst()();
    }
    expect(batcher.pendingChars, 0);
    expect(batcher.debugRestoring, isFalse);
    return _ReplayResult(terminal, times, written);
  } catch (_) {
    terminal.dispose();
    rethrow;
  } finally {
    batcher.dispose();
  }
}

Object _state(Terminal terminal) => [
  terminal.isUsingAltBuffer,
  terminal.mouseMode,
  for (final buffer in [terminal.mainBuffer, terminal.altBuffer]) ...[
    buffer.cursorX,
    buffer.cursorY,
    buffer.getText(),
    // Verify rendered attributes for the visible tail as well as raw text.
    for (
      var row = buffer.lines.length > 30 ? buffer.lines.length - 30 : 0;
      row < buffer.lines.length;
      row++
    )
      [
        for (var col = 0; col < buffer.lines[row].length; col++)
          [
            buffer.lines[row].getForeground(col),
            buffer.lines[row].getBackground(col),
            buffer.lines[row].getAttributes(col),
          ],
      ],
  ],
];
