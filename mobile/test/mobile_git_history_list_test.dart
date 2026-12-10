import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_history_list.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceGitCommit commit(int index) => MobileWorkspaceGitCommit(
  id: 'commit-$index',
  summary: 'Commit $index',
  message: '',
  author: 'Test',
  timestamp: index,
  parents: const [],
);

void main() {
  testWidgets(
    'deep anchor survives prepend, reorder, deletion and remount lazily',
    (tester) async {
      tester.view.physicalSize = const Size(320, 740);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      var rows = List<MobileWorkspaceGitCommit>.generate(1000, commit);
      var header = 80.0;
      var extent = 72.0;
      var query = '';
      var scope = 1;
      MobileGitHistoryAnchor saved = mobileGitHistoryTop;
      var builds = 0;
      var controller = ScrollController(keepScrollOffset: false);
      Future<void> render() async {
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: MobileGitHistoryList(
                key: ValueKey(scope),
                controller: controller,
                commits: rows,
                headers: [SizedBox(height: header)],
                footers: const [SizedBox(height: 80)],
                prototype: SizedBox(height: extent),
                rowBuilder: (_, index) {
                  builds++;
                  return Text(
                    rows[index].summary,
                    key: ValueKey('label-${rows[index].id}'),
                  );
                },
                initialAnchor: saved,
                query: query,
                onAnchorChanged: (anchor) => saved = anchor,
                onNotification: (_) => false,
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      }

      await render();
      controller.jumpTo(header + 600.25 * extent);
      await tester.pumpAndSettle();
      expect(saved.commitId, 'commit-600');
      expect(saved.fraction, closeTo(.25, .001));
      expect(find.byKey(const ValueKey('label-commit-600')), findsOneWidget);
      expect(builds, lessThan(80));
      builds = 0;

      rows = [commit(-2), commit(-1), ...rows];
      header = 140;
      await render();
      expect(saved.commitId, 'commit-600');
      expect(controller.offset, closeTo(header + 602.25 * extent, .5));
      expect(builds, lessThan(80));

      final reordered = List.of(rows);
      final moving = reordered.removeAt(602);
      rows = [...reordered.take(200), moving, ...reordered.skip(200)];
      await render();
      expect(saved.commitId, 'commit-600');
      expect(controller.offset, closeTo(header + 200.25 * extent, .5));

      rows = rows.where((row) => row.id != 'commit-600').toList();
      await render();
      expect(saved.commitId, 'commit-198');
      expect(controller.offset, closeTo(header + 200.25 * extent, .5));

      // A fresh route uses the exact retained commit, not the old raw offset.
      final old = controller;
      controller = ScrollController(keepScrollOffset: false);
      scope++;
      extent = 90;
      await render();
      old.dispose();
      expect(saved.commitId, 'commit-198');
      expect(controller.offset, closeTo(header + 200.25 * extent, .5));

      extent = 96;
      await render();
      expect(saved.commitId, 'commit-198');
      expect(controller.offset, closeTo(header + 200.25 * extent, .5));

      query = 'new filter';
      rows = rows.take(4).toList();
      await render();
      expect(controller.offset, 0);
      expect(saved.commitId, isNull);
      await tester.pumpWidget(const SizedBox());
      controller.dispose();
    },
  );
}
