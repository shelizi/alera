import 'dart:convert';

import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class _MemoryPlaces implements WorkbenchPlaceStore {
  String? saved;

  @override
  String? read() => saved;

  @override
  void write(String? place) => saved = place;
}

void main() {
  late _MemoryPlaces store;
  setUp(() => store = _MemoryPlaces());

  /// A page load: a new container over the storage the last one left.
  (WorkbenchPlaceController, List<String?>? Function()) load() {
    final container = ProviderContainer(
      overrides: [workbenchPlaceStoreProvider.overrideWithValue(store)],
    );
    addTearDown(container.dispose);
    return (
      container.read(workbenchPlaceControllerProvider.notifier),
      () => switch (container.read(workbenchPlaceControllerProvider)) {
        final place? => [place.runtimeId, place.workspaceId, place.tabId],
        null => null,
      },
    );
  }

  test('a reload returns to the same Host, workspace and terminal', () {
    load().$1
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openTerminal('workspace', 'tab');
    final (controller, place) = load();
    expect(place(), ['host', 'workspace', 'tab']);
    // Reopening the restored Host must not reset it.
    controller.openHost('host');
    expect(place(), ['host', 'workspace', 'tab']);
  });

  test('moving elsewhere drops the deeper levels', () {
    final (controller, place) = load();
    controller
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openTerminal('workspace', 'tab')
      ..openWorkspace('other')
      ..openTerminal('workspace', 'late');
    expect(place(), ['host', 'other', null]);
    controller.openHost('second');
    expect(place(), ['second', null, null]);
  });

  test('going back to the Host list leaves nothing to return to', () {
    load().$1
      ..openHost('host')
      ..close();
    expect(load().$2(), isNull);
  });

  test('a reload returns to the open file, and closing it to the terminal', () {
    const file = WorkbenchDocument(path: 'lib/a.dart', area: .staged);
    load().$1
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openTerminal('workspace', 'tab')
      ..openDocument('other', const .new(path: 'late'))
      ..openDocument('workspace', file);
    WorkbenchPlace place() => .fromJson(jsonDecode(store.saved!));
    expect(place().document, file);
    expect(place().showDocument, isTrue);
    final (controller, ids) = load();
    controller.openTerminal('workspace', 'tab');
    expect(place().document, file);
    expect(place().showDocument, isFalse);
    controller.closeDocument(file);
    expect(place().document, isNull);
    expect(ids(), ['host', 'workspace', 'tab']);
  });

  test('browsing files reuses one tab, except for a file being edited', () {
    const a = WorkbenchDocument(path: 'a');
    const b = WorkbenchDocument(path: 'b');
    const c = WorkbenchDocument(path: 'c');
    List<String> open() => [
      for (final document in WorkbenchPlace.fromJson(
        jsonDecode(store.saved!),
      ).documents)
        document.path,
    ];
    final (controller, _) = load();
    controller
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openDocument('workspace', a)
      ..openDocument('workspace', b);
    expect(open(), ['b']);
    controller.openDocument('workspace', c, keepCurrent: true);
    expect(open(), ['b', 'c']);
    controller
      ..openDocument('workspace', b)
      ..closeDocument(c);
    expect(open(), ['b']);
    expect(WorkbenchPlace.fromJson(jsonDecode(store.saved!)).document, b);
    controller.closeDocument(b);
    expect(open(), isEmpty);
    // Unsaved files come back with their workspace.
    controller.openWorkspace('other', documents: [a]);
    expect(open(), ['a']);
  });

  test('an open file takes the line it is opened at again', () {
    final container = ProviderContainer(
      overrides: [workbenchPlaceStoreProvider.overrideWithValue(store)],
    );
    addTearDown(container.dispose);
    final provider = workbenchPlaceControllerProvider;
    WorkbenchPlace place() => container.read(provider)!;
    final controller = container.read(provider.notifier)
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openDocument('workspace', const .new(path: 'a', line: 3))
      ..openDocument('workspace', const .new(path: 'a', line: 9));
    expect(place().documents.single.line, 9);
    expect(place().document!.line, 9);
    // Keeping its tab does not move the cursor back there.
    controller.keepDocument(const .new(path: 'a'));
    final kept = place().documents.single;
    expect((kept.line, kept.kept), (null, true));
    controller.openDocument('workspace', const .new(path: 'a', line: 4));
    expect((place().document!.line, place().document!.kept), (4, true));
  });

  test('a list of commits is not replaced and comes back after a reload', () {
    const graph = WorkbenchDocument.commitGraph;
    const history = WorkbenchDocument.historyOf('a');
    const a = WorkbenchDocument(path: 'a');
    const b = WorkbenchDocument(path: 'b');
    WorkbenchPlace place() => .fromJson(jsonDecode(store.saved!));
    final (controller, _) = load();
    controller
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openDocument('workspace', a)
      ..openDocument('workspace', graph)
      ..openDocument('workspace', history)
      ..openDocument('workspace', b)
      ..openDocument('workspace', graph)
      ..keepDocument(graph);
    expect(place().documents, [a, graph, history, b]);
    expect(place().document, graph);
    expect(place().showDocument, isTrue);
    expect({for (final open in place().documents) open.key}, hasLength(4));
    expect([graph.isFile, history.isFile, a.isFile], [false, false, true]);

    // Another workspace has its own tabs, and these are there on return.
    controller.openWorkspace('other');
    expect(place().documents, isEmpty);
    controller.openWorkspace('workspace', documents: [a]);
    expect(place().documents, [a, graph, history, b]);
    controller
      ..closeDocument(graph)
      ..openWorkspace('other')
      ..openWorkspace('workspace');
    expect(place().documents, [a, history, b]);
  });

  test('whole commits and comparisons have tabs that stay', () {
    const file = WorkbenchDocument(path: 'a');
    const commit = WorkbenchDocument.changesOf('c1', baseCommit: 'c0');
    const inCommit = WorkbenchDocument(
      path: 'a',
      commit: 'c1',
      baseCommit: 'c0',
    );
    WorkbenchDocument compared(String newest) =>
        .comparison(base: 'x', head: 'y', commit: newest, baseCommit: 'c0');
    WorkbenchPlace place() => .fromJson(jsonDecode(store.saved!));
    final (controller, _) = load();
    controller
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openDocument('workspace', commit)
      ..openDocument('workspace', compared('c1'))
      ..openDocument('workspace', file)
      ..openDocument('workspace', commit)
      ..openDocument('workspace', inCommit)
      ..openDocument('workspace', compared('c2'))
      ..keepDocument(commit);
    expect(place().documents, [commit, compared('c2'), file, inCommit]);
    // The same two branches are compared again as they are now.
    expect(place().documents[1].commit, 'c2');
    expect(place().document!.commit, 'c2');
    expect({for (final open in place().documents) open.key}, hasLength(4));
    expect(
      [for (final open in place().documents) (open.isWholeCommit, open.isFile)],
      [(true, false), (true, false), (false, true), (false, false)],
    );
  });

  test('open files follow a rename and close when they are deleted', () {
    const file = WorkbenchDocument(path: 'lib/a');
    const changes = WorkbenchDocument(path: 'lib/a', area: .unstaged);
    const moved = WorkbenchDocument(path: 'src/a');
    WorkbenchPlace place() => .fromJson(jsonDecode(store.saved!));
    final (controller, _) = load();
    controller
      ..openHost('host')
      ..openWorkspace('workspace')
      ..openDocument('workspace', changes)
      ..openDocument('workspace', file, keepCurrent: true)
      ..follow('other', 'lib', 'late')
      ..follow('workspace', 'lib', 'src');
    expect(place().documents, [changes, moved]);
    expect((place().document, place().showDocument), (moved, true));
    controller.follow('workspace', 'src', null);
    expect(place().documents, [changes]);
    expect(place().showDocument, isFalse);
  });

  test('a damaged record is ignored', () {
    store.saved = '{"runtimeId":1}';
    expect(load().$2(), isNull);
  });
}
