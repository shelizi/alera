import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/domain/source_control.dart';
import 'package:alera_web/src/features/workbench/presentation/change_list.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a touch screen has no Discard button beside Stage', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = .android;
    final discarded = <String>[];
    const entry = MobileWorkspaceGitStatusEntry(
      relativePath: 'notes.md',
      status: 'modified',
      staged: false,
      unstaged: true,
      untracked: false,
    );
    const ChangeRow change = (entry, MobileGitDiffArea.unstaged);
    var held = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ChangeList(
            lines: changeLines(
              const [change],
              byArea: true,
              asTree: false,
              collapsed: const {},
            ),
            changes: const [change],
            collapsed: const {},
            onToggle: (_) {},
            onOpen: (_) {},
            onMenu: (_, _) => held++,
            onStage: (_, {required stage}) {},
            onDiscard: discarded.addAll,
          ),
        ),
      ),
    );

    expect(find.byTooltip('Discard'), findsNothing);
    expect(find.byTooltip('Discard All'), findsNothing);
    expect(tester.getSize(find.byTooltip('Stage')).height, 40);
    // The file keeps its own menu, the group offers only what it had.
    await tester.tap(find.byTooltip('More Actions').last);
    expect(held, 1);
    await tester.tap(find.byTooltip('More Actions').first);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard All'));
    await tester.pumpAndSettle();
    expect(discarded, ['notes.md']);
    debugDefaultTargetPlatformOverride = null;
  });
}
