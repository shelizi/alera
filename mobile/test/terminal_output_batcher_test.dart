import 'dart:collection';

import 'package:alera_mobile/src/features/terminal/domain/terminal_output_batcher.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_restore_progress.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  // The batcher schedules frame callbacks, so the binding has to exist even
  // though these tests drive flushes by hand.
  TestWidgetsFlutterBinding.ensureInitialized();

  late List<String> writes;

  TerminalOutputBatcher batcher({int maxCharsPerFrame = 1024}) {
    final subject = TerminalOutputBatcher(
      write: writes.add,
      maxCharsPerFrame: maxCharsPerFrame,
      maxPendingChars: 4096,
    );
    addTearDown(subject.dispose);
    return subject;
  }

  setUp(() => writes = <String>[]);

  test('worker prefix precedes local historical suffix and live output', () {
    final phases = <bool>[];
    late final TerminalOutputBatcher subject;
    subject = TerminalOutputBatcher(
      write: (text) {
        writes.add(text);
        phases.add(subject.debugRestoring);
      },
      maxPendingChars: 8,
      minFlushInterval: Duration.zero,
      scheduleFrame: (_) {},
    );
    addTearDown(subject.dispose);
    subject.beginSnapshotDecode(70000);
    subject.addSnapshot('歷史');
    subject.add('discard!');
    subject.add('new-live');
    subject.flushFrame();
    expect(writes, isEmpty);
    expect(subject.debugRestoring, isTrue);
    expect(subject.droppedLiveOutput, isTrue);
    subject.finishSnapshotDecode('prefix-');
    subject.flushFrame();
    expect(writes, ['prefix-歷史']);
    expect(subject.debugRestoring, isFalse);
    subject.flushFrame();
    expect(writes, ['prefix-歷史', 'new-live']);
    expect(phases, [true, false]);
  });

  test('disposed decode gate ignores obsolete worker results', () {
    final subject = batcher();
    subject.beginSnapshotDecode(70000);
    subject.addSnapshot('old tail');
    subject.add('old live');
    subject.dispose();
    subject.finishSnapshotDecode('obsolete prefix');
    subject.flushFrame();
    expect(writes, isEmpty);
    expect(subject.pendingChars, 0);
    expect(subject.debugRestoring, isFalse);
  });

  test('a burst of chunks becomes one write per frame', () {
    // The behaviour that matters: without this each chunk parsed and repainted
    // on its own inside the same frame.
    final subject = batcher();

    for (var i = 0; i < 20; i++) {
      subject.add('chunk-$i ');
    }
    subject.flushFrame();

    expect(writes, hasLength(1));
    expect(writes.single, startsWith('chunk-0 '));
    expect(writes.single, endsWith('chunk-19 '));
  });

  test('output past the frame budget carries into the next frame', () {
    final subject = batcher(maxCharsPerFrame: 10);

    subject.add('a' * 25);
    subject.flushFrame();
    expect(writes, hasLength(1));
    expect(writes.single.length, 10);

    subject.flushFrame();
    subject.flushFrame();

    expect(writes.map((write) => write.length), <int>[10, 10, 5]);
    expect(writes.join(), 'a' * 25);
  });

  test('a partial drain retains the original chunk and advances its head', () {
    final subject = batcher(maxCharsPerFrame: 10);
    final original = 'a' * 25;

    subject.add(original);
    subject.flushFrame();

    expect(subject.debugPendingHeadStorage, same(original));
    expect(subject.debugPendingHeadOffset, 10);
  });

  test(
    'sustained output waits for the cadence floor after its first frame',
    () async {
      final frames = Queue<void Function()>();
      final subject = TerminalOutputBatcher(
        write: writes.add,
        minFlushInterval: const Duration(milliseconds: 50),
        scheduleFrame: frames.add,
      );
      addTearDown(subject.dispose);

      subject.add('first');
      expect(frames, hasLength(1));
      frames.removeFirst()();

      subject.add('second');
      expect(subject.debugFlushDeferred, isTrue);
      expect(frames, isEmpty);

      await Future.pause(const Duration(milliseconds: 100));

      expect(subject.debugFlushDeferred, isFalse);
      expect(frames, hasLength(1));
      frames.removeFirst()();
      expect(writes, <String>['first', 'second']);
    },
  );

  test(
    'large restore uses consecutive frames without relaxing live cadence',
    () {
      final frames = Queue<void Function()>();
      final subject = TerminalOutputBatcher(
        write: writes.add,
        maxCharsPerFrame: 64 * 1024,
        adaptiveRestoreBudget: false,
        minFlushInterval: const Duration(seconds: 30),
        scheduleFrame: frames.add,
      );
      addTearDown(subject.dispose);
      // A 1 MiB restore should request exactly sixteen consecutive frames,
      // not sixteen independently throttled live flushes.
      final history = 's' * (1024 * 1024);
      subject.addSnapshot(history);
      subject.add('live');
      for (var frame = 0; frame < 16; frame++) {
        expect(frames, hasLength(1));
        frames.removeFirst()();
        expect(writes.last.length, 64 * 1024);
        expect(subject.debugRestoring, frame < 15);
      }
      expect(writes.join(), history);
      expect(subject.pendingChars, 4);
      expect(frames, isEmpty);
      expect(subject.debugFlushDeferred, isTrue);
      subject.flushFrame();
      expect(writes.last, 'live');
      expect(subject.pendingChars, 0);
    },
  );

  test(
    'adaptive replay reacts to measured cost without changing live writes',
    () {
      final frames = Queue<void Function()>();
      final costs = Queue<Duration>.of([
        const Duration(milliseconds: 16), // slow: 8 Ki -> 2 Ki
        const Duration(milliseconds: 1), // cheap: 2 Ki -> 3 Ki
        const Duration(milliseconds: 5), // slow: 3 Ki -> 2.25 Ki
        const Duration(milliseconds: 3), // stable
      ]);
      late final TerminalOutputBatcher subject;
      final replayPhases = <bool>[];
      subject = TerminalOutputBatcher(
        write: (text) {
          writes.add(text);
          replayPhases.add(subject.debugRestoring);
        },
        scheduleFrame: frames.add,
        minFlushInterval: Duration.zero,
        measureRestoreWrite: (write) {
          write();
          return costs.isEmpty
              ? const Duration(milliseconds: 3)
              : costs.removeFirst();
        },
      );
      addTearDown(subject.dispose);
      final history = ('x' * 8191 + '😀') * 4;
      subject.addSnapshot(history);
      subject.add('l' * 20000);
      expect(subject.debugRestoreFrameBudget, 8192);
      frames.removeFirst()();
      expect(writes.single.length, 8191); // preserve the surrogate boundary
      expect(subject.debugRestoreFrameBudget, 1792);
      frames.removeFirst()();
      expect(subject.debugRestoreFrameBudget, 2688);
      frames.removeFirst()();
      expect(subject.debugRestoreFrameBudget, 2048);
      while (subject.debugRestoring) {
        expect(frames, hasLength(1));
        frames.removeFirst()();
      }
      expect(writes.join(), history);
      expect(replayPhases.every((restoring) => restoring), isTrue);
      expect(subject.pendingChars, 20000);
      frames.removeFirst()();
      expect(writes.last, 'l' * 20000);
      expect(replayPhases.last, isFalse);
      expect(subject.pendingChars, 0);
    },
  );

  test('a runaway process cannot grow the backlog without bound', () {
    final subject = TerminalOutputBatcher(
      write: writes.add,
      maxCharsPerFrame: 100,
      maxPendingChars: 50,
    );
    addTearDown(subject.dispose);

    for (var i = 0; i < 10; i++) {
      subject.add('x' * 30);
    }

    expect(subject.pendingChars, lessThanOrEqualTo(50));
    expect(subject.droppedLiveOutput, isTrue);
  });

  test('a snapshot is exempt from the backlog cap', () {
    // It is a bounded one-shot payload, so trimming it would silently drop
    // restored history.
    final subject = TerminalOutputBatcher(
      write: writes.add,
      maxCharsPerFrame: 1000,
      maxPendingChars: 50,
    );
    addTearDown(subject.dispose);

    subject.addSnapshot('y' * 300);

    expect(subject.pendingChars, 300);
    expect(subject.droppedLiveOutput, isFalse);
  });

  test('live backlog trimming never discards a restore snapshot', () {
    final subject = TerminalOutputBatcher(
      write: writes.add,
      maxCharsPerFrame: 1000,
      maxPendingChars: 50,
    );
    addTearDown(subject.dispose);

    subject.addSnapshot('s' * 300);
    subject.add('l' * 120);

    expect(subject.pendingChars, 350);
    while (subject.pendingChars > 0) {
      subject.flushFrame();
    }
    expect(writes.join(), '${'s' * 300}${'l' * 50}');
  });

  test('never splits a surrogate pair across frames', () {
    final subject = batcher(maxCharsPerFrame: 3);
    // Two UTF-16 code units each.
    const emoji = '😀😀';

    subject.add('ab$emoji');
    subject.flushFrame();
    subject.flushFrame();
    subject.flushFrame();

    expect(writes.join(), 'ab$emoji');
    for (final write in writes) {
      expect(
        write.runes.any((rune) => rune >= 0xD800 && rune <= 0xDFFF),
        isFalse,
        reason: 'a half surrogate would render as a broken glyph',
      );
    }
  });

  test('empty input is ignored', () {
    final subject = batcher();

    subject.add('');
    subject.flushFrame();

    expect(writes, isEmpty);
  });

  test('dispose drops pending output', () {
    final subject = batcher();

    subject.add('pending');
    subject.dispose();
    subject.flushFrame();

    expect(writes, isEmpty);
    expect(subject.pendingChars, 0);
  });

  group('restore progress', () {
    late List<TerminalRestoreProgress?> reported;

    TerminalOutputBatcher restoring({int maxCharsPerFrame = 100}) {
      final subject = TerminalOutputBatcher(
        write: writes.add,
        onRestoreProgress: reported.add,
        maxCharsPerFrame: maxCharsPerFrame,
        maxPendingChars: 4096,
      );
      addTearDown(subject.dispose);
      return subject;
    }

    setUp(() => reported = <TerminalRestoreProgress?>[]);

    test('is reported before the first frame draws any of the snapshot', () {
      // The cover has to be up before the emulator is written to, or the first
      // 64 KB of history is already on screen when it appears.
      final subject = restoring();

      subject.addSnapshot('s' * 250);

      expect(writes, isEmpty);
      expect(reported.single?.totalChars, 250);
      expect(reported.single?.writtenChars, 0);
    });

    test('advances per frame and clears once the snapshot is fully in', () {
      final subject = restoring();

      subject.addSnapshot('s' * 250);
      subject.flushFrame();
      subject.flushFrame();
      subject.flushFrame();

      expect(reported.map((progress) => progress?.writtenChars), <int?>[
        0,
        100,
        200,
        null,
      ]);
      expect(subject.debugRestoring, isFalse);
    });

    test('live output queued behind a restore does not hold the cover up', () {
      // The cover is for the history replay. Output that arrived while it
      // drained is ordinary live output and must not extend the wait.
      final subject = restoring();

      subject.addSnapshot('s' * 100);
      subject.add('l' * 500);
      subject.flushFrame();

      expect(reported.last, isNull);
      expect(subject.pendingChars, 500);
    });

    test('historical and live queries never share an emulator write', () {
      final restoringAtWrite = <bool>[];
      late final TerminalOutputBatcher subject;
      subject = TerminalOutputBatcher(
        write: (text) {
          writes.add(text);
          restoringAtWrite.add(subject.debugRestoring);
        },
        maxCharsPerFrame: 100,
        minFlushInterval: Duration.zero,
      );
      addTearDown(subject.dispose);
      subject.addSnapshot('history query');
      subject.add('live query');
      subject.flushFrame();
      expect(writes, ['history query']);
      expect(subject.debugRestoring, isFalse);
      subject.flushFrame();
      expect(writes, ['history query', 'live query']);
      expect(restoringAtWrite, [true, false]);
    });

    test('a batcher discarded mid-restore takes its own cover down', () {
      // Replacing the emulator disposes the batcher; nothing else would clear
      // a progress value left behind, and the cover would never lift.
      final subject = restoring();

      subject.addSnapshot('s' * 250);
      subject.dispose();

      expect(reported.last, isNull);
    });

    test('a batcher that never restored reports nothing on dispose', () {
      final subject = restoring();

      subject.add('live');
      subject.flushFrame();
      subject.dispose();

      expect(reported, isEmpty);
    });
  });
}
