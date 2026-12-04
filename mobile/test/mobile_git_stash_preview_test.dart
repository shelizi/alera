import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_preview_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

final oid = 'b' * 40;
Map<String, Object?> wire() => {
  'workspaceId': 'ws',
  'oid': oid,
  'stagedPatch': '@@ -1 +1 @@\n-old\n+staged\n',
  'unstagedPatch': '@@ -1 +1 @@\n-staged\n+working\n',
  'stagedTruncated': false,
  'unstagedTruncated': true,
};

void main() {
  test('stash preview accepts empty patches and rejects invalid payloads', () {
    expect(
      MobileGitStashPreview.fromJson({...wire(), 'stagedPatch': ''})
          .stagedPatch,
      isEmpty,
    );
    expect(
      () => MobileGitStashPreview.fromJson({
        ...wire(),
        'unstagedPatch': 'a' * (256 * 1024 + 1),
      }),
      throwsFormatException,
    );
    expect(
      () => MobileGitStashPreview.fromJson({...wire(), 'oid': 'stash@{0}'}),
      throwsFormatException,
    );
  });

  testWidgets('stash preview switches staged and unstaged without reloading', (
    tester,
  ) async {
    var loads = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: WorkspaceGitStashPreviewScreen(
          workspaceId: 'ws',
          item: MobileGitStashItem(oid: oid, message: 'Saved work'),
          load: () async {
            loads++;
            return MobileGitStashPreview.fromJson(wire());
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    final staged = tester.widget<MobileGitPatchView>(
      find.byType(MobileGitPatchView),
    );
    expect(staged.patch, contains('+staged'));
    expect(staged.truncated, false);
    await tester.tap(find.text('Unstaged'));
    await tester.pumpAndSettle();
    final unstaged = tester.widget<MobileGitPatchView>(
      find.byType(MobileGitPatchView),
    );
    expect(unstaged.patch, contains('+working'));
    expect(unstaged.truncated, true);
    expect(loads, 1);
  });

  testWidgets('stash preview rejects mismatched workspace and can retry', (
    tester,
  ) async {
    var loads = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: WorkspaceGitStashPreviewScreen(
          workspaceId: 'ws',
          item: MobileGitStashItem(oid: oid, message: 'Saved work'),
          load: () async => MobileGitStashPreview.fromJson({
            ...wire(),
            'workspaceId': ++loads == 1 ? 'other' : 'ws',
          }),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(MobileGitPatchView), findsNothing);
    await tester.tap(find.text('Retry'));
    await tester.pumpAndSettle();
    expect(find.byType(MobileGitPatchView), findsOneWidget);
    expect(loads, 2);
  });
}
