import 'dart:async';

import 'package:alera_mobile/src/features/workbench/application/mobile_git_history_perf.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('profiling is disabled unless the build explicitly opts in', () {
    final container = ProviderContainer();
    addTearDown(container.dispose);
    if (!const bool.fromEnvironment('ALERA_GIT_HISTORY_PERF')) {
      expect(container.read(mobileGitHistoryPerfProvider), isNull);
    }
    MobileGitHistoryTiming? disabled;
    final future = Future.value(1);
    expect(disabled.timeClient(() => future), same(future));
    expect(disabled.timeShared(() => future), same(future));
  });

  test('joined readers distinguish actual client calls from shared wait', () async {
    var now = 0;
    final samples = <Map<String, Object?>>[];
    final perf = MobileGitHistoryPerf(nowUs: () => now, emit: samples.add);
    final owner = perf.begin('historyOpen');
    final reader = perf.begin('historyOpen');
    final pending = Completer<int>();
    final original = owner.timeShared(
      () => owner.timeClient(() => pending.future),
    );
    now = 20000;
    final joined = reader.timeShared(() => original);
    reader.frame(fresh: false);
    now = 220000;
    pending.complete(60);
    expect(await original, 60);
    expect(await joined, 60);
    for (final attempt in [owner, reader]) {
      attempt.dataReady(commits: 60, refs: 12);
    }
    now = 230000;
    owner.frame(fresh: true);
    reader.frame(fresh: true);
    owner.frame(fresh: true);
    reader.fail();
    expect(samples, hasLength(2));
    expect(samples[0], {
      'entry': 'historyOpen',
      'outcome': 'ok',
      'clientCalls': 1,
      'clientWaitUs': 220000,
      'sharedReadWaitUs': 220000,
      'firstFrameUs': 230000,
      'firstFrameCached': false,
      'dataReadyUs': 220000,
      'freshFrameUs': 230000,
      'readyToFrameUs': 10000,
      'commits': 60,
      'refs': 12,
    });
    expect(samples[1]['clientCalls'], 0);
    expect(samples[1]['clientWaitUs'], 0);
    expect(samples[1]['sharedReadWaitUs'], 200000);
    expect(samples[1]['firstFrameUs'], 20000);
    expect(samples[1]['firstFrameCached'], true);
    expect(samples[1]['freshFrameUs'], 230000);
  });

  test('a diagnostics sink failure never escapes to the history view', () {
    final timing = MobileGitHistoryPerf(
      nowUs: () => 0,
      emit: (_) => throw StateError('diagnostics sink failed'),
    ).begin('historyOpen');
    timing.dataReady(commits: 1, refs: 1);
    expect(() => timing.frame(fresh: true), returnsNormally);
    expect(timing.finished, isTrue);
  });

  test('failed load never reports fresh frame or error contents', () async {
    var now = 10;
    final samples = <Map<String, Object?>>[];
    final timing = MobileGitHistoryPerf(
      nowUs: () => now,
      emit: samples.add,
    ).begin('graphOpen');
    timing.frame(fresh: true); // No verified data yet.
    expect(samples, isEmpty);
    timing.frame(fresh: false);
    now = 42;
    await expectLater(
      timing.timeClient<int>(() => Future.error(StateError('private path'))),
      throwsStateError,
    );
    timing.fail();
    timing.dataReady(commits: 1, refs: 1);
    timing.frame(fresh: true);
    expect(samples, hasLength(1));
    expect(samples.single['outcome'], 'failed');
    expect(samples.single['clientCalls'], 1);
    expect(samples.single['firstFrameCached'], true);
    expect(samples.single['freshFrameUs'], isNull);
    expect(samples.single['dataReadyUs'], isNull);
    expect(samples.single.toString(), isNot(contains('private path')));
  });
}
