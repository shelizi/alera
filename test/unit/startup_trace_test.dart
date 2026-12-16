import 'dart:async';

import 'package:alera/src/shared/infra/performance/startup_trace.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('slow step is reported without cancelling or rerunning it', () async {
    final lines = <String>[];
    final trace = StartupTrace(
      write: lines.add,
      slowAfter: const Duration(milliseconds: 5),
    );
    final completer = Completer<int>();
    var calls = 0;
    final result = trace.measure('step', () {
      calls++;
      return completer.future;
    });
    await Future<void>.delayed(const Duration(milliseconds: 30));
    expect(lines.map((line) => line.split(' ').last), [
      'step.begin',
      'step.pending',
    ]);
    completer.complete(42);
    expect(await result, 42);
    expect(calls, 1);
    expect(lines.last, endsWith('step.ok'));
  });

  test(
    'failure keeps the original error without recording its message',
    () async {
      final lines = <String>[];
      final trace = StartupTrace(write: lines.add);
      final failure = StateError('private detail');
      await expectLater(
        trace.measure<void>('step', () async => throw failure),
        throwsA(same(failure)),
      );
      expect(lines.last, endsWith('step.error.StateError'));
      expect(lines.join(), isNot(contains('private detail')));
    },
  );

  test('unavailable diagnostic storage never breaks the step', () async {
    final trace = StartupTrace(write: (_) => throw StateError('disk error'));
    expect(await trace.measure('step', () async => 7), 7);
  });
}
