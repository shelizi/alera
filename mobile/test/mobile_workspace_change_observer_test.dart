import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_change_observer.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

class _Host implements MobileRuntimeClient {
  _Host({this.supportsWorkspaceWatch = true});
  @override
  final bool supportsWorkspaceWatch;
  final changes = StreamController<MobileRuntimeEvent>.broadcast();
  final starts = <(String, String)>[];
  final stops = <String>[];
  final replies = <Completer<void>>[];

  @override
  Stream<MobileRuntimeEvent> get events => changes.stream;

  @override
  Future<void> startWorkspaceFileWatch(String workspaceId, String watchId) {
    starts.add((workspaceId, watchId));
    final reply = Completer<void>();
    replies.add(reply);
    return reply.future;
  }

  @override
  Future<void> stopWorkspaceFileWatch(String watchId) async {
    stops.add(watchId);
  }

  void changed(String workspace, {bool stopped = false}) {
    changes.add(
      MobileRuntimeEvent('workspaceFilesChanged', {
        'workspaceId': workspace,
        'watchStopped': stopped,
      }),
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  testWidgets('hide and scope switch cancel even unacknowledged watch IDs', (
    tester,
  ) async {
    final first = _Host();
    final next = _Host();
    addTearDown(first.changes.close);
    addTearDown(next.changes.close);
    var refreshes = 0;
    final observer = MobileWorkspaceChangeObserver(
      onChanged: () => refreshes++,
    );
    addTearDown(observer.dispose);
    observer.bind(first, 'a');
    expect(first.starts.length, 1);
    final firstId = first.starts.single.$2;
    observer.bind(first, 'a');
    expect(first.starts.length, 1);
    observer.bind(first, 'a', active: false);
    expect(first.stops, [firstId]);
    first.replies.single.complete();
    await tester.pump(const Duration(seconds: 1));
    expect(refreshes, 0);
    observer.bind(first, 'a');
    expect(first.starts.length, 2);
    first.replies[1].complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    expect(refreshes, 1);
    observer.bind(next, 'b');
    expect(first.stops, contains(first.starts[1].$2));
    expect(next.starts.single.$1, 'b');
    next.replies.single.complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    expect(refreshes, 2);
    first.changed('a');
    next.changed('a');
    await tester.pump(const Duration(seconds: 1));
    expect(refreshes, 2);
    for (var i = 0; i < 1000; i++) {
      next.changed('b');
    }
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    expect(refreshes, 3);
    observer.didChangeAppLifecycleState(AppLifecycleState.paused);
    expect(next.stops, contains(next.starts.single.$2));
    observer.didChangeAppLifecycleState(AppLifecycleState.resumed);
    expect(next.starts.length, 2);
    next.replies[1].complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 120));
    expect(refreshes, 4);
  });

  testWidgets(
    'older Host never opens a watch and stopped watches retry only finitely',
    (tester) async {
      final legacy = _Host(supportsWorkspaceWatch: false);
      final host = _Host();
      addTearDown(legacy.changes.close);
      addTearDown(host.changes.close);
      var refreshes = 0;
      final observer = MobileWorkspaceChangeObserver(
        onChanged: () => refreshes++,
      );
      addTearDown(observer.dispose);
      observer.bind(legacy, 'w');
      expect(legacy.starts, isEmpty);
      legacy.changed('w');
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 120));
      expect(refreshes, 1);
      observer.bind(host, 'w');
      for (var i = 0; i < 4; i++) {
        expect(host.starts.length, i + 1);
        host.replies[i].completeError(StateError('watch unavailable'));
        await tester.pump();
        await tester.pump(const Duration(seconds: 3));
      }
      await tester.pump(const Duration(seconds: 10));
      expect(host.starts.length, 4);
      expect(host.stops.toSet().length, 4);
      observer.bind(host, 'w', active: false);
      observer.bind(host, 'w');
      expect(host.starts.length, 5);
      host.replies[4].complete();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 120));
      host.changed('w', stopped: true);
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      expect(host.starts.length, 6);
      host.replies[5].complete();
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 120));
    },
  );
}
