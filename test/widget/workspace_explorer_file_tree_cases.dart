part of 'workspace_explorer_test.dart';

class _MemoryExplorerExpansionStore extends WorkspaceExplorerExpansionStore {
  final Map<String, List<String>> states = {};
  String _key(Workspace workspace) => '${workspace.hostId}:${workspace.id}:${workspace.path}';

  @override
  Future<List<String>?> load(Workspace workspace) async => states[_key(workspace)];

  @override
  Future<void> save(Workspace workspace, Iterable<String> expanded) async {
    states[_key(workspace)] = expanded.toList()..sort();
  }
}

void _registerWorkspaceExplorerFileTreeTests() {
  testWidgets('Explorer split click does not consume ordinary Ctrl selection', (
    tester,
  ) async {
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = [
        _file('one.dart'),
        _file('two.dart'),
        _directory('src', hasChildrenHint: false),
      ];
    final opened = <String>[];
    final beside = <String>[];
    await _pumpExplorer(
      tester,
      service,
      onOpenFile: opened.add,
      onOpenFileBeside: beside.add,
    );
    await tester.tap(find.text('one.dart'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.tap(find.text('two.dart'));
    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    await tester.tap(find.text('two.dart'));
    await tester.tap(find.text('src'));
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(opened, ['one.dart']);
    expect(beside, ['two.dart']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Explorer restores persisted folders after complete remount', (tester) async {
    final store = _MemoryExplorerExpansionStore();
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = [_directory('src', hasChildrenHint: true)]
      ..childrenByDirectory['src'] = [_directory('src/inner', hasChildrenHint: true)]
      ..childrenByDirectory['src/inner'] = [_file('src/inner/main.dart')];
    final workspace = _workspace();
    await _pumpExplorer(tester, service, workspace: workspace, expansionStore: store);
    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('inner'));
    await tester.pumpAndSettle();
    expect(find.text('main.dart'), findsOneWidget);
    expect(await store.load(workspace), ['src', 'src/inner']);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
    await _pumpExplorer(tester, service, workspace: workspace, expansionStore: store);
    expect(find.text('main.dart'), findsOneWidget);
    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    expect(find.text('main.dart'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
    await _pumpExplorer(tester, service, workspace: workspace, expansionStore: store);
    expect(find.text('main.dart'), findsNothing);
    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    expect(find.text('main.dart'), findsOneWidget);
  });

  testWidgets('Ctrl+F from Explorer tree refocuses its file filter', (
    tester,
  ) async {
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
        _file('readme.md'),
      ];
    await _pumpExplorer(tester, service);
    final input = find.descendant(
      of: find.byKey(const ValueKey('workspace-explorer-filter-input')),
      matching: find.byType(TextField),
    );
    final field = tester.widget<TextField>(input);
    await tester.enterText(input, 'read');
    await tester.pumpAndSettle();

    // The file-tree background owns focus, not the filter input.
    await tester.tapAt(const Offset(220, 450));
    await tester.pump();
    expect(field.focusNode?.hasFocus, isFalse);

    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pumpAndSettle();
    expect(field.focusNode?.hasFocus, isTrue);
    expect(field.controller?.text, 'read');
    expect(
      field.controller?.selection,
      const TextSelection(baseOffset: 0, extentOffset: 4),
    );

    // Repeating Ctrl+F in the filter selects its query again.
    field.controller!.selection = const TextSelection.collapsed(offset: 2);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await tester.pump();
    expect(
      field.controller?.selection,
      const TextSelection(baseOffset: 0, extentOffset: 4),
    );
  });

  testWidgets('long Explorer names show their full text on hover', (
    tester,
  ) async {
    const filename =
        'this-is-a-very-long-filename-that-cannot-fit-in-the-explorer-panel.dart';
    const folder =
        'this-is-a-very-long-directory-name-that-cannot-fit-in-the-panel';
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
        _file(filename),
        _directory(folder, hasChildrenHint: false),
      ];
    final opened = <String>[];
    await _pumpExplorer(tester, service, onOpenFile: opened.add);

    expect(find.byTooltip(filename), findsOneWidget);
    expect(find.byTooltip(folder), findsOneWidget);
    final fileLabel = tester.widget<Text>(find.text(filename));
    expect(fileLabel.maxLines, 1);
    expect(fileLabel.overflow, TextOverflow.ellipsis);

    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.text(filename)));
    await tester.pump(const Duration(milliseconds: 800));
    expect(find.text(filename), findsNWidgets(2));

    await mouse.moveTo(Offset.zero);
    await tester.pumpAndSettle();
    await tester.tap(find.text(filename));
    expect(opened, <String>[filename]);
  });

  testWidgets('Explorer file hover includes its local last modified time', (
    tester,
  ) async {
    final modified = DateTime(2026, 12, 2, 13, 45, 7);
    const filename = 'updated.txt';
    const message = 'updated.txt\nLast Modified: 2026-12-02 13:45:07';
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
        _file(filename, modifiedMillis: modified.millisecondsSinceEpoch),
        _file('unknown.txt'),
        _directory('folder', hasChildrenHint: false),
      ];
    await _pumpExplorer(tester, service);
    expect(find.byTooltip(message), findsOneWidget);
    expect(find.byTooltip('unknown.txt'), findsOneWidget);
    expect(find.byTooltip('folder'), findsOneWidget);

    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.text(filename)));
    await tester.pump(const Duration(milliseconds: 800));
    expect(find.text(message), findsOneWidget);
    expect(service.modifiedLookupPaths, isEmpty);
  });

  testWidgets('Explorer filter reads unloaded file metadata only on hover', (
    tester,
  ) async {
    const path = 'lib/deep/target.dart';
    final service = _FakeWorkspaceFileService()
      ..quickOpenEntries = <String>[path]
      ..modifiedByPath[path] = DateTime(2026, 12, 2, 13, 45, 7);
    await _pumpExplorer(tester, service);
    await tester.enterText(find.byType(TextField), 'target');
    await tester.pumpAndSettle();
    expect(find.byTooltip(path), findsOneWidget);
    expect(service.modifiedLookupPaths, isEmpty);

    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: Offset.zero);
    await mouse.moveTo(tester.getCenter(find.text('target.dart')));
    await tester.pumpAndSettle();
    const message = '$path\nLast Modified: 2026-12-02 13:45:07';
    expect(find.byTooltip(message), findsOneWidget);
    expect(service.modifiedLookupPaths, <String>[path]);

    await mouse.moveTo(Offset.zero);
    await tester.pumpAndSettle();
    service.modifiedByPath[path] = DateTime(2026, 12, 2, 14, 1, 0);
    await mouse.moveTo(tester.getCenter(find.text('target.dart')));
    await tester.pumpAndSettle();
    expect(
      find.byTooltip('$path\nLast Modified: 2026-12-02 14:01:00'),
      findsOneWidget,
    );
    expect(service.modifiedLookupPaths, <String>[path, path]);
  });

  testWidgets('branch change replaces files from the previous checkout', (
    tester,
  ) async {
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = [_file('old-branch.txt')];
    final workspace = _workspace().copyWith(branch: 'main');
    await _pumpExplorer(tester, service, workspace: workspace);
    expect(find.text('old-branch.txt'), findsOneWidget);
    service.childrenByDirectory[''] = [_file('new-branch.txt')];
    await _pumpExplorer(
      tester,
      service,
      workspace: workspace.copyWith(branch: 'feature'),
    );
    expect(find.text('old-branch.txt'), findsNothing);
    expect(find.text('new-branch.txt'), findsOneWidget);
  });

  testWidgets('single click toggles folders and rows expose click cursors', (
    tester,
  ) async {
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
        _directory('src', hasChildrenHint: true),
        _file('readme.md'),
      ]
      ..childrenByDirectory['src'] = <native.WorkspaceFileEntry>[
        _file('src/main.dart'),
      ];
    final opened = <String>[];

    await _pumpExplorer(tester, service, onOpenFile: opened.add);

    expect(find.text('src'), findsOneWidget);
    expect(find.text('main.dart'), findsNothing);
    expect(find.byType(SvgPicture), findsNWidgets(2));
    expect(
      find.ancestor(
        of: find.text('src'),
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is MouseRegion &&
              widget.cursor == SystemMouseCursors.click,
        ),
      ),
      findsOneWidget,
    );

    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    expect(find.text('main.dart'), findsOneWidget);

    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    expect(find.text('main.dart'), findsNothing);

    await tester.tap(find.text('readme.md'));
    await tester.pumpAndSettle();
    expect(opened, <String>['readme.md']);
  });

  testWidgets('second tap on the same file keeps it open', (tester) async {
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
        _file('readme.md'),
      ];
    final opened = <String>[];
    final kept = <String>[];
    var now = DateTime.utc(2026, 12, 30);

    await _pumpExplorer(
      tester,
      service,
      onOpenFile: opened.add,
      onOpenFilePermanently: kept.add,
      now: () => now,
    );

    await tester.tap(find.text('readme.md'));
    await tester.pump();
    now = now.add(const Duration(milliseconds: 299));
    await tester.tap(find.text('readme.md'));
    await tester.pump();

    expect(opened, <String>['readme.md', 'readme.md']);
    expect(kept, <String>['readme.md']);
  });

  testWidgets(
    'refresh prunes stale expanded children after a folder disappears',
    (tester) async {
      final service = _FakeWorkspaceFileService()
        ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
          _directory('src', hasChildrenHint: true),
        ]
        ..childrenByDirectory['src'] = <native.WorkspaceFileEntry>[
          _file('src/main.dart'),
        ];

      await _pumpExplorer(tester, service);
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(find.text('main.dart'), findsOneWidget);

      service.childrenByDirectory[''] = const <native.WorkspaceFileEntry>[];
      await tester.tap(find.byTooltip('Refresh'));
      await tester.pumpAndSettle();

      expect(find.text('src'), findsNothing);
      expect(find.text('main.dart'), findsNothing);
    },
  );

  testWidgets(
    'refresh keeps expanded folders open and updates their contents',
    (tester) async {
      final service = _FakeWorkspaceFileService()
        ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
          _directory('src', hasChildrenHint: true),
        ]
        ..childrenByDirectory['src'] = <native.WorkspaceFileEntry>[
          _file('src/old.dart'),
        ];

      await _pumpExplorer(tester, service);
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(find.text('old.dart'), findsOneWidget);

      service.childrenByDirectory['src'] = <native.WorkspaceFileEntry>[
        _file('src/new.dart'),
      ];
      await tester.tap(find.byTooltip('Refresh'));
      await tester.pumpAndSettle();

      expect(find.text('old.dart'), findsNothing);
      expect(find.text('new.dart'), findsOneWidget);
    },
  );

  testWidgets('native watcher refreshes loaded directories after changes', (
    tester,
  ) async {
    final service = _FakeWorkspaceFileService()
      ..childrenByDirectory[''] = <native.WorkspaceFileEntry>[
        _file('readme.md'),
      ];

    await _pumpExplorer(tester, service);
    expect(find.text('external.dart'), findsNothing);

    service.childrenByDirectory[''] = <native.WorkspaceFileEntry>[
      _file('external.dart'),
      _file('readme.md'),
    ];
    service.emitWatchBatch(<String>['']);
    await _pumpWatchedRefresh(tester);

    expect(find.text('external.dart'), findsOneWidget);
    expect(service.watchedPathUpdates.last, contains(''));
  });
}
