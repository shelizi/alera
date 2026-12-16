import 'dart:async';

import 'package:alera/src/features/workbench/application/workspace_search_watch_pool.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter_test/flutter_test.dart';

typedef _Handle = native.WorkspaceExplorerWatcherHandle;
typedef _Batch = native.WorkspaceExplorerWatchBatch;

Future<void> flush() => Future<void>.delayed(Duration.zero);

class _Backend {
  final paths = <String>[];
  final stopped = <String>[];
  final streams = <String, StreamController<_Batch>>{};
  final gates = <String, Completer<_Handle>>{};

  Future<_Handle> start({required String workspacePath}) async {
    paths.add(workspacePath);
    final gate = gates[workspacePath];
    final handle = gate == null
        ? _Handle(id: 'watch-${paths.length}')
        : await gate.future;
    streams[handle.id] = StreamController<_Batch>.broadcast(sync: true);
    return handle;
  }

  Stream<_Batch> events({required _Handle handle}) =>
      streams[handle.id]!.stream;

  Future<void> stop({required _Handle handle}) async {
    stopped.add(handle.id);
    await streams.remove(handle.id)?.close();
  }

  void emit(String id) => streams[id]!.add(
    const _Batch(
      directoryRelativePaths: [],
      changedRelativePaths: ['src/new.dart'],
      coalescedEventCount: 1,
    ),
  );

  WorkspaceSearchWatchPool pool() =>
      WorkspaceSearchWatchPool(start: start, events: events, stop: stop);
}

void main() {
  test(
    'two search surfaces share one native handle until final release',
    () async {
      final backend = _Backend();
      final pool = backend.pool();
      addTearDown(pool.dispose);
      final events = <String>[];
      final attached = <String>[];
      void Function() join(String name) => pool.acquire(
        workspacePath: '/repo',
        onBatch: (_) => events.add(name),
        onAttached: () => attached.add(name),
        onLost: () {},
      );
      final releaseSearch = join('text');
      final releaseQuickOpen = join('quick-open');
      await flush();
      expect(backend.paths, ['/repo']);
      expect(attached, ['text', 'quick-open']);
      backend.emit('watch-1');
      expect(events, ['text', 'quick-open']);
      releaseQuickOpen();
      releaseQuickOpen();
      await flush();
      expect(backend.stopped, isEmpty);
      backend.emit('watch-1');
      expect(events, ['text', 'quick-open', 'text']);
      releaseSearch();
      await flush();
      expect(backend.stopped, ['watch-1']);
    },
  );

  test('retired pending watcher cannot publish into next workspace', () async {
    final backend = _Backend();
    final oldGate = Completer<_Handle>();
    backend.gates['/old'] = oldGate;
    final pool = backend.pool();
    addTearDown(pool.dispose);
    final events = <String>[];
    final releaseOld = pool.acquire(
      workspacePath: '/old',
      onBatch: (_) => events.add('old event'),
      onAttached: () => events.add('old attached'),
      onLost: () {},
    );
    await flush();
    releaseOld();
    final releaseNew = pool.acquire(
      workspacePath: '/new',
      onBatch: (_) => events.add('new event'),
      onAttached: () => events.add('new attached'),
      onLost: () {},
    );
    await flush();
    oldGate.complete(const _Handle(id: 'late-old'));
    await flush();
    expect(backend.stopped, ['late-old']);
    backend.emit('watch-2');
    expect(events, ['new attached', 'new event']);
    releaseNew();
    await flush();
    expect(backend.stopped, ['late-old', 'watch-2']);
  });

  testWidgets('one reconnect restores every remaining lease', (tester) async {
    final backend = _Backend();
    final pool = backend.pool();
    addTearDown(pool.dispose);
    final events = <String>[];
    final first = pool.acquire(
      workspacePath: '/repo',
      onBatch: (_) => events.add('first event'),
      onAttached: () => events.add('first attached'),
      onLost: () => events.add('first lost'),
    );
    final second = pool.acquire(
      workspacePath: '/repo',
      onBatch: (_) => events.add('second event'),
      onAttached: () => events.add('second attached'),
      onLost: () => events.add('second lost'),
    );
    await tester.pump();
    unawaited(backend.streams['watch-1']!.close());
    await tester.pump();
    expect(events, [
      'first attached',
      'second attached',
      'first lost',
      'second lost',
    ]);
    first();
    await tester.pump(const Duration(milliseconds: 300));
    expect(backend.paths, ['/repo', '/repo']);
    backend.emit('watch-2');
    expect(events, [
      'first attached',
      'second attached',
      'first lost',
      'second lost',
      'second attached',
      'second event',
    ]);
    second();
    await tester.pump();
    expect(backend.stopped, ['watch-1', 'watch-2']);
  });
}
