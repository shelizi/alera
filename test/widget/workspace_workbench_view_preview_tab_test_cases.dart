part of 'workspace_workbench_view_test.dart';

void _registerWorkspaceWorkbenchViewPreviewTabTests() {
  for (final platform in [TargetPlatform.windows, TargetPlatform.macOS]) {
    testWidgets(
      'Markdown source button opens beside its original pane on $platform',
      (tester) async {
        final source = _tab(
          'markdown-origin',
          title: 'readme.md',
          kind: .markdownViewer,
          filePath: 'docs/readme.md',
        );
        final opened =
            <
              ({
                String path,
                String origin,
                WorkbenchBesideFileKind kind,
                String? fragment,
              })
            >[];
        await _pumpWorkbenchView(
          tester,
          tabs: [source],
          terminalRuntime: terminalRuntime,
          layout: WorkbenchLayout.single(
            workspaceId: _workspaceId,
            tabIds: [source.id],
          ),
          createdTabs: createdTabs,
          selectedTabs: selectedTabs,
          closedTabs: closedTabs,
          closedTabGroups: closedTabGroups,
          renamedTabs: renamedTabs,
          movedTabs: movedTabs,
          splitGroups: splitGroups,
          mergedGroups: mergedGroups,
          updatedRatios: updatedRatios,
          fileContent: '# Introduction\n\nSample text.',
          size: const Size(740, 530),
          platform: platform,
          onOpenFileBeside:
              ({
                required relativePath,
                required originTabId,
                required kind,
                fragment,
              }) async {
                opened.add((
                  path: relativePath,
                  origin: originTabId,
                  kind: kind,
                  fragment: fragment,
                ));
              },
        );
        await tester.pumpAndSettle();
        final button = find.byTooltip('Open source file');
        expect(button, findsOneWidget);
        await tester.tap(button);
        await tester.pump();
        expect(opened, isEmpty);
        final modifier = platform == TargetPlatform.macOS
            ? LogicalKeyboardKey.metaLeft
            : LogicalKeyboardKey.controlLeft;
        await tester.sendKeyDownEvent(modifier);
        await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
        await tester.tap(button);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
        await tester.sendKeyUpEvent(modifier);
        await tester.pumpAndSettle();
        expect(opened, [
          (
            path: 'docs/readme.md',
            origin: source.id,
            kind: WorkbenchBesideFileKind.editor,
            fragment: null,
          ),
        ]);
      },
    );
  }
  testWidgets('preview file tabs render italic titles', (tester) async {
    final terminalTab = _tab('tab-1', title: 'Terminal');
    final previewTab = _tab(
      'tab-2',
      title: 'main.dart',
      kind: .editor,
      filePath: 'lib/main.dart',
      preview: true,
    );

    await _pumpWorkbenchView(
      tester,
      tabs: <WorkspaceTabRecord>[terminalTab, previewTab],
      terminalRuntime: terminalRuntime,
      layout: WorkbenchLayout(
        workspaceId: _workspaceId,
        root: .leaf('group-a'),
        groups: <String, WorkbenchPaneGroup>{
          'group-a': WorkbenchPaneGroup(
            id: 'group-a',
            tabIds: <String>[terminalTab.id, previewTab.id],
            activeTabId: terminalTab.id,
          ),
        },
        activeGroupId: 'group-a',
      ),
      createdTabs: createdTabs,
      selectedTabs: selectedTabs,
      closedTabs: closedTabs,
      closedTabGroups: closedTabGroups,
      renamedTabs: renamedTabs,
      movedTabs: movedTabs,
      splitGroups: splitGroups,
      mergedGroups: mergedGroups,
      updatedRatios: updatedRatios,
      keptPreviewTabs: <String>[],
    );

    final title = tester.widget<Text>(find.text('main.dart'));
    expect(title.style?.fontStyle, FontStyle.italic);
  });

  testWidgets('preview tab context menu offers Keep Open', (tester) async {
    final terminalTab = _tab('tab-1', title: 'Terminal');
    final previewTab = _tab(
      'tab-2',
      title: 'main.dart',
      kind: .editor,
      filePath: 'lib/main.dart',
      preview: true,
    );
    final keptPreviewTabs = <String>[];

    await _pumpWorkbenchView(
      tester,
      tabs: <WorkspaceTabRecord>[terminalTab, previewTab],
      terminalRuntime: terminalRuntime,
      layout: WorkbenchLayout(
        workspaceId: _workspaceId,
        root: .leaf('group-a'),
        groups: <String, WorkbenchPaneGroup>{
          'group-a': WorkbenchPaneGroup(
            id: 'group-a',
            tabIds: <String>[terminalTab.id, previewTab.id],
            activeTabId: terminalTab.id,
          ),
        },
        activeGroupId: 'group-a',
      ),
      createdTabs: createdTabs,
      selectedTabs: selectedTabs,
      closedTabs: closedTabs,
      closedTabGroups: closedTabGroups,
      renamedTabs: renamedTabs,
      movedTabs: movedTabs,
      splitGroups: splitGroups,
      mergedGroups: mergedGroups,
      updatedRatios: updatedRatios,
      keptPreviewTabs: keptPreviewTabs,
    );

    await _openTabContextMenu(tester, 'main.dart');
    expect(find.text('Keep Open'), findsOneWidget);
    await tester.tap(find.text('Keep Open'));
    await tester.pumpAndSettle();
    expect(keptPreviewTabs, <String>[previewTab.id]);
  });

  testWidgets('Keep Open is hidden when preview keep is unavailable', (
    tester,
  ) async {
    final previewTab = _tab(
      'tab-1',
      title: 'main.dart',
      kind: .editor,
      filePath: 'lib/main.dart',
      preview: true,
    );
    final terminalTab = _tab('tab-2', title: 'Terminal');

    await _pumpWorkbenchView(
      tester,
      tabs: <WorkspaceTabRecord>[terminalTab, previewTab],
      terminalRuntime: terminalRuntime,
      layout: WorkbenchLayout(
        workspaceId: _workspaceId,
        root: .leaf('group-a'),
        groups: <String, WorkbenchPaneGroup>{
          'group-a': WorkbenchPaneGroup(
            id: 'group-a',
            tabIds: <String>[terminalTab.id, previewTab.id],
            activeTabId: terminalTab.id,
          ),
        },
        activeGroupId: 'group-a',
      ),
      createdTabs: createdTabs,
      selectedTabs: selectedTabs,
      closedTabs: closedTabs,
      closedTabGroups: closedTabGroups,
      renamedTabs: renamedTabs,
      movedTabs: movedTabs,
      splitGroups: splitGroups,
      mergedGroups: mergedGroups,
      updatedRatios: updatedRatios,
    );

    await _openTabContextMenu(tester, 'main.dart');
    expect(find.text('Keep Open'), findsNothing);
  });

  testWidgets('double activating a preview tab keeps it open', (tester) async {
    final previewTab = _tab('tab-1', title: 'Terminal', preview: true);
    final keptPreviewTabs = <String>[];

    await _pumpWorkbenchView(
      tester,
      tabs: <WorkspaceTabRecord>[previewTab],
      terminalRuntime: terminalRuntime,
      layout: .single(
        workspaceId: _workspaceId,
        tabIds: <String>[previewTab.id],
      ),
      createdTabs: createdTabs,
      selectedTabs: selectedTabs,
      closedTabs: closedTabs,
      closedTabGroups: closedTabGroups,
      renamedTabs: renamedTabs,
      movedTabs: movedTabs,
      splitGroups: splitGroups,
      mergedGroups: mergedGroups,
      updatedRatios: updatedRatios,
      keptPreviewTabs: keptPreviewTabs,
    );

    await tester.tap(find.text('Terminal'));
    await tester.pump();
    await tester.tap(find.text('Terminal'));
    await tester.pump();

    expect(keptPreviewTabs, <String>[previewTab.id]);
  });
}
