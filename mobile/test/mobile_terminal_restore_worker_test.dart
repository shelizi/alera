import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_restore_worker.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_lazy_terminal.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_replay_safety_scanner.dart';
import 'package:flutter/foundation.dart' show debugPrintSynchronously;
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/core.dart';

void main() {
  test(
    'historical scanner accepts closed TUI effects, live scanner stays strict',
    () {
      const text =
          '\x1b]0;專案😀\x07\x1b]2;title\x1b\\'
          '\x1b[6n\x1b[?6n\x1b[5n\x1b[c\x1b[?u'
          '\x1b[?2026h\x1b[32mworking\x1b[0m\x1b[?2026l';
      final scanner = TerminalReplaySafetyScanner(allowHistoricalEffects: true);
      for (final byte in utf8.encode(text)) {
        expect(scanner.add([byte]), isTrue);
      }
      expect(scanner.isComplete, isTrue);
      expect(TerminalReplaySafetyScanner().add(utf8.encode(text)), isFalse);
      for (final bad in [
        '\x1b]52;c;YWJj\x07',
        '\x1b]8;;https://example.org\x1b\\',
        '\x1b]2;unterminated',
        '\x1b[?2026h',
        '\x1b]2;${'x' * 4097}\x07',
        '\x1b[?1004h',
        '\x1b[>1u',
        '\x1bPqdata\x1b\\',
      ]) {
        final s = TerminalReplaySafetyScanner(allowHistoricalEffects: true);
        expect(s.add(utf8.encode(bad)) && s.isComplete, isFalse);
      }
    },
  );

  test(
    'large real worker proves a complete historical TUI recording',
    () async {
      final recording =
          '\x1b]0;專案\x07\x1b[6n'
          '\x1b[?2026h${'row abcdefghijklmnopqrstuvwxyz\r\n' * 20000}'
          '\x1b[?2026l\x1b[?u';
      final bytes = Uint8List.fromList(utf8.encode(recording));
      final terminal = await restoreMobileTerminalInWorker(
        bytes,
        80,
        24,
      ) as MobileLazyTerminal;
      addTearDown(terminal.dispose);
      expect(terminal.takeVerifiedReplayPrefix(bytes.length), isTrue);
      expect(terminal.takeVerifiedReplayPrefix(bytes.length), isFalse);
      expect(terminal.synchronizedUpdateMode, isFalse);
      expect(terminal.hasDeferredHistory, isTrue);
    },
  );

  test('completed synchronized updates can transfer a real parser', () async {
    final terminal = await restoreMobileTerminalInWorker(
      Uint8List.fromList(utf8.encode('\x1b[?2026hworking\x1b[?2026l\r\n')),
      80,
      24,
    );
    addTearDown(terminal.dispose);
    expect(terminal.synchronizedUpdateMode, isFalse);
    terminal.write('done');
    expect(terminal.buffer.getText(), contains('done'));
  });

  test('large native worker moves deferred history with the live parser', () async {
    final recording = List.generate(
      10000,
      (i) => 'row-$i ${'abcdef' * 9}\r\n',
    ).join();
    final bytes = Uint8List.fromList(utf8.encode(recording));
    expect(bytes.length, greaterThan(mobileTerminalRestoreWorkerThreshold));
    final clock = Stopwatch()..start();
    final terminal = await restoreMobileTerminalInWorker(
      bytes,
      100,
      24,
    ) as MobileLazyTerminal;
    final workerMs = clock.elapsedMilliseconds;
    addTearDown(terminal.dispose);
    final initial = terminal.buffer.height;
    final deferred = terminal.deferredRows;
    expect(initial, 300);
    expect(deferred, greaterThan(9000));
    final ref =
        Terminal(
            maxLines: 40000,
            preserveOrphanCombiningMarks: true,
            reflowWithHiddenCursor: true,
          )
          ..resize(100, 24)
          ..write(recording);
    addTearDown(ref.dispose);
    clock
      ..reset()
      ..start();
    ref.resize(42, 32);
    final fullResizeUs = clock.elapsedMicroseconds;
    clock
      ..reset()
      ..start();
    terminal.resize(42, 32);
    final lazyResizeUs = clock.elapsedMicroseconds;
    final tailAfterResize = terminal.buffer.height;
    expect(tailAfterResize, lessThan(ref.buffer.height));
    terminal.write('LIVE');
    ref.write('LIVE');
    clock
      ..reset()
      ..start();
    final firstPageRows = terminal.loadEarlier();
    final firstPageUs = clock.elapsedMicroseconds;
    expect(firstPageRows, greaterThan(0));
    terminal.hydrateHistory();
    expect(terminal.buffer.height, ref.buffer.height);
    expect(terminal.buffer.getText(), ref.buffer.getText());
    // Synthetic benchmark, not a mobile-device performance assertion.
    debugPrintSynchronously(
      'bytes=${bytes.length} workerMs=$workerMs active=$initial deferred=$deferred '
      'tailAfterResize=$tailAfterResize fullResizeUs=$fullResizeUs '
      'lazyResizeUs=$lazyResizeUs firstPageRows=$firstPageRows firstPageUs=$firstPageUs',
    );
  });

  test('active synchronized update requires fallback instead of transferring a timer', () async {
    await expectLater(
      restoreMobileTerminalInWorker(
        Uint8List.fromList(utf8.encode('\x1b[?2026hpartial')),
        80,
        24,
      ),
      throwsA(isA<StateError>()),
    );
  });

  test('worker transfers real parser, buffers and partial VT state', () async {
    final prefix =
        '${List.generate(2000, (i) => '\x1b[31mrow $i 中文\x1b[0m\r\n').join()}'
        '\x1b[?1049h\x1b[?2004h\x1b[?1000h\x1b[32mTUI\x1b[3';
    final terminal = await restoreMobileTerminalInWorker(
      Uint8List.fromList(utf8.encode(prefix)),
      80,
      24,
    );
    addTearDown(terminal.dispose);
    final reference =
        Terminal(maxLines: 40000, preserveOrphanCombiningMarks: true)
          ..resize(80, 24)
          ..write(prefix);
    addTearDown(reference.dispose);
    expect(terminal.isUsingAltBuffer, isTrue);
    expect(terminal.mainBuffer.height, reference.mainBuffer.height);
    const suffix = '4m界\x1b[?1049l\r\nnext';
    terminal.write(suffix);
    reference.write(suffix);
    expect(terminal.isUsingAltBuffer, isFalse);
    expect(terminal.buffer.height, reference.buffer.height);
    for (var i = 0; i < reference.buffer.height; i++) {
      expect(
        terminal.buffer.lines[i].data,
        orderedEquals(reference.buffer.lines[i].data),
      );
    }
    expect(terminal.buffer.cursorX, reference.buffer.cursorX);
    expect(terminal.buffer.cursorY, reference.buffer.cursorY);
  });
}
