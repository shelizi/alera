part of 'workspace_workbench_view_test.dart';

typedef _DroppedOnPane = ({List<String> paths, String groupId});

void _registerWorkspaceWorkbenchViewFileDropTests() {
  group('files dropped from the computer', () {
    late List<_DroppedOnPane> dropped;
    setUp(() => dropped = <_DroppedOnPane>[]);

    Future<void> pump(WidgetTester tester, List<WorkspaceTabRecord> tabs) =>
        _pumpWorkbenchView(
          tester,
          tabs: tabs,
          layout: .single(
            workspaceId: _workspaceId,
            tabIds: <String>[for (final tab in tabs) tab.id],
            groupId: 'group-a',
          ),
          terminalRuntime: terminalRuntime,
          createdTabs: createdTabs,
          selectedTabs: selectedTabs,
          closedTabs: closedTabs,
          closedTabGroups: closedTabGroups,
          renamedTabs: renamedTabs,
          movedTabs: movedTabs,
          splitGroups: splitGroups,
          mergedGroups: mergedGroups,
          updatedRatios: updatedRatios,
          size: const Size(800, 500),
          onOpenDroppedFiles: (paths, {required targetGroupId}) =>
              dropped.add((paths: paths, groupId: targetGroupId)),
        );

    // The platform reports a drop to every target under the pointer.
    void drop(WidgetTester tester, Offset at, {bool finish = true}) {
      for (final element in find.byType(DropTarget).evaluate().toList()) {
        final target = element.widget as DropTarget;
        final bounds = tester.getRect(find.byWidget(target));
        if (!target.enable || !bounds.contains(at)) continue;
        if (!finish) {
          target.onDragEntered?.call(
            DropEventDetails(localPosition: Offset.zero, globalPosition: at),
          );
          continue;
        }
        target.onDragDone?.call(
          DropDoneDetails(
            files: <DropItem>[
              DropItemFile('/outside/a.txt'),
              DropItemFile('/outside/b.txt'),
            ],
            localPosition: Offset.zero,
            globalPosition: at,
          ),
        );
      }
    }

    // An image needs no native text buffer in this test.
    final editor = _tab(
      'editor',
      title: 'logo.png',
      kind: WorkspaceTabKind.editor,
      filePath: 'logo.png',
    );

    testWidgets('open from the tab strip, also from its empty part', (
      tester,
    ) async {
      await pump(tester, <WorkspaceTabRecord>[editor]);
      final strip = tester.getRect(find.byType(DropTarget).first);

      drop(tester, tester.getCenter(find.text('logo.png').first));
      drop(tester, strip.centerRight - const Offset(120, 0));
      await tester.pump();

      expect(dropped, hasLength(2));
      expect(dropped.first.paths, <String>['/outside/a.txt', '/outside/b.txt']);
      expect(dropped.first.groupId, 'group-a');
    });

    testWidgets('open from the editor and show where they will land', (
      tester,
    ) async {
      await pump(tester, <WorkspaceTabRecord>[editor]);
      final content = tester.getRect(find.byType(DropTarget).at(1));

      drop(tester, content.center, finish: false);
      await tester.pump();
      expect(find.text('Drop to open the files'), findsOneWidget);

      drop(tester, content.center);
      await tester.pump();
      expect(find.text('Drop to open the files'), findsNothing);
      expect(dropped, hasLength(1));
    });

    testWidgets('stay with the terminal when one is shown', (tester) async {
      final terminal = _tab('terminal', title: 'Terminal 1');
      await pump(tester, <WorkspaceTabRecord>[terminal]);
      final content = tester.getRect(find.byType(DropTarget).at(1));

      drop(tester, content.center);
      await tester.pump();
      expect(dropped, isEmpty);

      drop(tester, tester.getCenter(find.text('Terminal 1').first));
      expect(dropped, hasLength(1));
    });

    testWidgets('are ignored below a dialog', (tester) async {
      await pump(tester, <WorkspaceTabRecord>[editor]);
      final at = tester.getRect(find.byType(DropTarget).at(1)).center;
      unawaited(
        showDialog<void>(
          context: tester.element(find.byType(WorkspaceWorkbenchView)),
          builder: (_) => const SizedBox.expand(),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));

      drop(tester, at);
      expect(dropped, isEmpty);
    });

    testWidgets('are marked in their tab with the full path', (tester) async {
      await pump(tester, <WorkspaceTabRecord>[
        editor,
        _tab(
          'outside',
          title: 'photo.png',
          kind: WorkspaceTabKind.editor,
          externalFilePath: '/outside/photo.png',
        ),
      ]);

      expect(
        find.byKey(const Key('workspace-tab-outside-project')),
        findsOneWidget,
      );
      expect(
        find.byTooltip('/outside/photo.png\nOutside the project'),
        findsWidgets,
      );
    });
  });
}
