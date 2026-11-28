import 'dart:async';

import 'package:alera/src/features/workbench/application/workspace_explorer_watch_refresh_queue.dart';
import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const debounce = Duration(milliseconds: 120);

  test('overdue trailing refresh merges a storm without new timers', () {
    fakeAsync((clock) {
      final read = Completer<void>();
      final batches = <List<String>>[];
      var timerCreations = 0;
      Zone.current
          .fork(
            specification: ZoneSpecification(
              createTimer: (self, parent, zone, duration, callback) {
                timerCreations++;
                return parent.createTimer(zone, duration, callback);
              },
            ),
          )
          .run(() {
            final queue = WorkspaceExplorerWatchRefreshQueue(
              refresh: (paths) {
                batches.add(paths);
                return batches.length == 1 ? read.future : Future<void>.value();
              },
              debounce: debounce,
              maxWait: const Duration(milliseconds: 750),
            );

            queue.enqueue(const ['src'], immediate: true);
            queue.enqueue(const ['lib', 'lib']);
            expect(timerCreations, 2);
            clock.elapse(debounce);
            expect(clock.nonPeriodicTimerCount, 0);
            final before = timerCreations;
            for (var i = 0; i < 2048; i++) {
              queue.enqueue(['lib', 'dir-${i % 8}', 'lib']);
            }
            expect(timerCreations, before);
            expect(clock.nonPeriodicTimerCount, 0);
            clock.elapse(const Duration(seconds: 1));
            expect(batches, [
              ['src'],
            ]);

            read.complete();
            clock.flushMicrotasks();
            expect(batches, [
              ['src'],
              ['lib', for (var i = 0; i < 8; i++) 'dir-$i'],
            ]);
            expect(clock.nonPeriodicTimerCount, 0);

            // A fresh batch after draining must still obey its quiet period.
            queue.enqueue(const ['after']);
            clock.elapse(debounce - const Duration(milliseconds: 1));
            expect(batches, hasLength(2));
            clock.elapse(const Duration(milliseconds: 1));
            clock.flushMicrotasks();
            expect(batches.last, ['after']);
            queue.dispose();
          });
    });
  });

  test('max-wait expiry and urgent recovery retire trailing timers', () {
    for (final immediate in [false, true]) {
      fakeAsync((clock) {
        final read = Completer<void>();
        final batches = <List<String>>[];
        final queue = WorkspaceExplorerWatchRefreshQueue(
          refresh: (paths) {
            batches.add(paths);
            return batches.length == 1 ? read.future : Future<void>.value();
          },
          debounce: debounce,
          maxWait: const Duration(milliseconds: 250),
        );
        queue.enqueue(const ['active'], immediate: true);
        queue.enqueue(const ['first']);
        for (var i = 0; i < 3; i++) {
          clock.elapse(const Duration(milliseconds: 60));
          queue.enqueue(['dir-$i']);
        }
        if (immediate) {
          queue.enqueue(const ['recovery'], immediate: true);
        } else {
          clock.elapse(const Duration(milliseconds: 70));
        }
        expect(clock.nonPeriodicTimerCount, 0);
        queue.enqueue(const ['last', 'first']);
        expect(clock.nonPeriodicTimerCount, 0);
        read.complete();
        clock.flushMicrotasks();
        expect(batches, [
          ['active'],
          [
            'first',
            'dir-0',
            'dir-1',
            'dir-2',
            if (immediate) 'recovery',
            'last',
          ],
        ]);
        queue.dispose();
      });
    }
  });

  test('overdue retired batch cannot block next workspace after failure', () {
    fakeAsync((clock) {
      final oldRead = Completer<void>();
      final newRead = Completer<void>();
      final batches = <List<String>>[];
      final queue = WorkspaceExplorerWatchRefreshQueue(
        refresh: (paths) {
          batches.add(paths);
          if (paths.contains('old')) return oldRead.future;
          if (paths.contains('new')) return newRead.future;
          return Future<void>.value();
        },
      );
      queue.enqueue(const ['old'], immediate: true);
      queue.enqueue(const ['old-pending']);
      clock.elapse(debounce);
      expect(clock.nonPeriodicTimerCount, 0);
      queue.clear();
      queue.enqueue(const ['new'], immediate: true);
      queue.enqueue(const ['new-pending']);
      expect(clock.nonPeriodicTimerCount, 2);
      oldRead.completeError(StateError('retired'));
      clock.flushMicrotasks();
      expect(batches, [
        ['old'],
        ['new'],
      ]);
      clock.elapse(debounce);
      expect(clock.nonPeriodicTimerCount, 0);
      newRead.completeError(StateError('failed'));
      clock.flushMicrotasks();
      expect(batches, [
        ['old'],
        ['new'],
        ['new-pending'],
      ]);
      queue.dispose();
    });
  });

  test('coalesces file storms and deduplicates directories', () {
    fakeAsync((clock) {
      final batches = <List<String>>[];
      final queue = WorkspaceExplorerWatchRefreshQueue(
        refresh: (paths) async => batches.add(paths),
        debounce: debounce,
      );

      queue.enqueue(const ['lib', 'lib']);
      clock.elapse(const Duration(milliseconds: 60));
      queue.enqueue(const ['lib', 'test']);
      clock.elapse(const Duration(milliseconds: 119));
      expect(batches, isEmpty);

      clock.elapse(const Duration(milliseconds: 1));
      clock.flushMicrotasks();
      expect(batches, [
        <String>['lib', 'test'],
      ]);
      queue.dispose();
    });
  });

  test('in-flight read coalesces trailing events', () {
    fakeAsync((clock) {
      final firstRead = Completer<void>();
      final batches = <List<String>>[];
      final queue = WorkspaceExplorerWatchRefreshQueue(
        refresh: (paths) {
          batches.add(paths);
          if (batches.length == 1) return firstRead.future;
          return Future<void>.value();
        },
        debounce: debounce,
      );

      queue.enqueue(const ['lib'], immediate: true);
      expect(batches, [
        <String>['lib'],
      ]);
      queue.enqueue(const ['test']);
      queue.enqueue(const ['test', 'docs']);
      clock.elapse(debounce * 3);
      expect(batches, hasLength(1));

      firstRead.complete();
      clock.flushMicrotasks();
      clock.elapse(debounce);
      clock.flushMicrotasks();
      expect(batches, [
        <String>['lib'],
        <String>['test', 'docs'],
      ]);
      queue.dispose();
    });
  });

  test('watcher recovery drains immediately after in-flight read', () {
    fakeAsync((clock) {
      final firstRead = Completer<void>();
      final batches = <List<String>>[];
      final queue = WorkspaceExplorerWatchRefreshQueue(
        refresh: (paths) {
          batches.add(paths);
          if (batches.length == 1) return firstRead.future;
          return Future<void>.value();
        },
      );

      queue.enqueue(const ['src'], immediate: true);
      queue.enqueue(const [''], immediate: true);
      firstRead.complete();
      clock.flushMicrotasks();
      expect(batches, [
        <String>['src'],
        <String>[''],
      ]);
      queue.dispose();
    });
  });

  test('clear and dispose cancel queued events', () {
    fakeAsync((clock) {
      final batches = <List<String>>[];
      final queue = WorkspaceExplorerWatchRefreshQueue(
        refresh: (paths) async => batches.add(paths),
      );

      queue.enqueue(const ['old-workspace']);
      queue.clear();
      clock.elapse(debounce * 2);
      expect(batches, isEmpty);

      queue.enqueue(const ['new-workspace']);
      clock.elapse(debounce);
      clock.flushMicrotasks();
      expect(batches, [
        <String>['new-workspace'],
      ]);

      queue.dispose();
      queue.enqueue(const ['ignored'], immediate: true);
      clock.elapse(debounce * 2);
      expect(batches, hasLength(1));
    });
  });
  test('continuous changes never starve Explorer refresh', () {
    fakeAsync((clock) {
      final batches = <List<String>>[];
      final queue = WorkspaceExplorerWatchRefreshQueue(
        refresh: (paths) async => batches.add(paths),
        debounce: const Duration(milliseconds: 120),
        maxWait: const Duration(milliseconds: 350),
      );

      for (var index = 0; index < 40; index++) {
        queue.enqueue(const ['lib', 'lib', 'src']);
        clock.elapse(const Duration(milliseconds: 40));
      }

      // No 120-ms idle gap occurred, but the 350-ms maximum wait forces
      // several snapshots instead of hiding all updates until the build ends.
      expect(batches.length, greaterThanOrEqualTo(4));
      expect(batches.length, lessThan(9));
      expect(batches.every((batch) => batch.length == 2), isTrue);
      queue.dispose();
    });
  });

  test('a due trailing batch runs when an in-flight scan completes', () {
    fakeAsync((clock) {
      final firstRead = Completer<void>();
      final batches = <List<String>>[];
      final queue = WorkspaceExplorerWatchRefreshQueue(
        refresh: (paths) {
          batches.add(paths);
          return batches.length == 1 ? firstRead.future : Future<void>.value();
        },
        debounce: const Duration(milliseconds: 120),
        maxWait: const Duration(milliseconds: 250),
      );
      queue.enqueue(const ['src'], immediate: true);
      for (var index = 0; index < 20; index++) {
        queue.enqueue(const ['test']);
        clock.elapse(const Duration(milliseconds: 30));
      }
      expect(batches, [
        <String>['src'],
      ]);
      firstRead.complete();
      clock.flushMicrotasks();
      expect(batches, [
        <String>['src'],
        <String>['test'],
      ]);
      queue.dispose();
    });
  });

  test(
    'switch detaches a blocked old read without releasing new in-flight work',
    () {
      fakeAsync((clock) {
        final oldRead = Completer<void>();
        final newRead = Completer<void>();
        final batches = <List<String>>[];
        final queue = WorkspaceExplorerWatchRefreshQueue(
          refresh: (paths) {
            batches.add(paths);
            if (paths.contains('old')) return oldRead.future;
            if (paths.contains('new')) return newRead.future;
            return Future<void>.value();
          },
        );

        queue.enqueue(const ['old'], immediate: true);
        queue.enqueue(const ['old-trailing']);
        queue.clear(); // Workspace changes while the old Git read is blocked.
        queue.enqueue(const ['new'], immediate: true);
        expect(batches, [
          <String>['old'],
          <String>['new'],
        ]);

        queue.enqueue(const ['new-trailing']);
        clock.elapse(const Duration(milliseconds: 800));
        expect(batches, hasLength(2));
        oldRead.complete();
        clock.flushMicrotasks();
        // The retired read must not clear the new generation's in-flight flag.
        expect(batches, hasLength(2));

        newRead.complete();
        clock.flushMicrotasks();
        expect(batches, [
          <String>['old'],
          <String>['new'],
          <String>['new-trailing'],
        ]);
        queue.dispose();
      });
    },
  );
}
