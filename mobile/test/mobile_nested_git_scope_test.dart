import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_scope_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> scopeJson({String root = 'packages/inner'}) => {
  'workspaceId': 'ws',
  'gitRoot': root,
  'branch': 'main',
  'detachedHead': false,
  'checkoutSupported': false,
  'truncated': false,
  'items': [
    {
      'relativePath': 'note.txt',
      'status': 'modified',
      'staged': true,
      'unstaged': true,
      'untracked': false,
    },
    {
      'relativePath': 'new.txt',
      'status': 'added',
      'staged': false,
      'unstaged': true,
      'untracked': true,
    },
  ],
};
Map<String, Object?> patchJson({
  String root = 'packages/inner',
  String area = 'staged',
}) => {
  'workspaceId': 'ws',
  'gitRoot': root,
  'relativePath': 'note.txt',
  'area': area,
  'fullContext': false,
  'truncated': false,
  'patch': '@@ -1 +1 @@\n-old\n+inner\n',
};

class _Client implements MobileRuntimeClient {
  final statuses = <String>[];
  final patches = <(String, String, MobileGitDiffArea)>[];
  Completer<MobileWorkspaceFileDiff>? pending;
  @override
  bool get supportsNestedGitScope => true;
  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    expect(workspaceId, 'ws');
    statuses.add(gitRoot);
    return MobileNestedGitScope.parse(
      scopeJson(root: gitRoot),
      workspaceId,
      gitRoot,
    );
  }

  @override
  Future<MobileWorkspaceFileDiff> loadNestedGitPatch(
    MobileNestedGitScope scope,
    String path,
    MobileGitDiffArea area,
  ) async {
    patches.add((scope.gitRoot, path, area));
    if (pending != null) return pending!.future;
    return parseNestedGitPatch(
      patchJson(root: scope.gitRoot, area: area.name),
      scope,
      path,
      area,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(
  WidgetTester tester,
  _Client client,
  bool Function() current,
) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: WorkspaceNestedGitScopeScreen(
          hostId: 'host',
          workspaceId: 'ws',
          workspaceName: 'Workspace',
          gitRoot: 'packages/inner',
          client: client,
          isCurrent: current,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  test('nested status and patches require exact root and change area', () {
    final scope = MobileNestedGitScope.parse(
      scopeJson(),
      'ws',
      'packages/inner',
    );
    expect(
      scope.changes(MobileGitDiffArea.staged).single.relativePath,
      'note.txt',
    );
    expect(
      scope.changes(MobileGitDiffArea.unstaged).single.relativePath,
      'note.txt',
    );
    expect(
      scope.changes(MobileGitDiffArea.untracked).single.relativePath,
      'new.txt',
    );
    expect(
      parseNestedGitPatch(
        patchJson(),
        scope,
        'note.txt',
        MobileGitDiffArea.staged,
      ).patch,
      contains('+inner'),
    );
    for (final change in <Map<String, Object?>>[
      {'workspaceId': 'other'},
      {'gitRoot': 'outer'},
      {'checkoutSupported': true},
      {'truncated': null},
      {
        'items': [
          {
            'relativePath': '../outside',
            'status': 'modified',
            'staged': true,
            'unstaged': false,
            'untracked': false,
          },
        ],
      },
    ]) {
      expect(
        () => MobileNestedGitScope.parse(
          scopeJson()..addAll(change),
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
    }
    for (final change in <Map<String, Object?>>[
      {'workspaceId': 'other'},
      {'gitRoot': 'outer'},
      {'area': 'unstaged'},
      {'relativePath': 'other.txt'},
      {'fullContext': true},
    ]) {
      expect(
        () => parseNestedGitPatch(
          patchJson()..addAll(change),
          scope,
          'note.txt',
          MobileGitDiffArea.staged,
        ),
        throwsFormatException,
      );
    }
    expect(
      () => parseNestedGitPatch(
        patchJson(),
        scope,
        'note.txt',
        MobileGitDiffArea.untracked,
      ),
      throwsFormatException,
    );
    expect(validNestedGitPath('../outside'), isFalse);
    expect(validNestedGitPath('packages/.git'), isFalse);
  });
  testWidgets(
    '320dp nested source control groups exact changes and opens selected patch without root mutations',
    (tester) async {
      final client = _Client();
      await _mount(tester, client, () => true);
      expect(client.statuses, ['packages/inner']);
      expect(find.text('/packages/inner'), findsOneWidget);
      expect(find.text('Nested repository · Read-only'), findsOneWidget);
      expect(find.text('Staged · 1'), findsOneWidget);
      expect(find.text('Unstaged · 1'), findsOneWidget);
      final staged = find.byKey(const ValueKey('nested-git-staged-note.txt'));
      await tester.ensureVisible(staged);
      await tester.tap(staged);
      await tester.pumpAndSettle();
      expect(client.patches, [
        ('packages/inner', 'note.txt', MobileGitDiffArea.staged),
      ]);
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(find.text('/packages/inner · Staged'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('nested-git-workspace-root')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets('retired Host cannot display a late nested patch', (
    tester,
  ) async {
    final client = _Client()..pending = Completer<MobileWorkspaceFileDiff>();
    var current = true;
    await _mount(tester, client, () => current);
    await tester.tap(find.byKey(const ValueKey('nested-git-staged-note.txt')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    client.pending!.complete(
      parseNestedGitPatch(
        patchJson(),
        MobileNestedGitScope.parse(scopeJson(), 'ws', 'packages/inner'),
        'note.txt',
        MobileGitDiffArea.staged,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(MobileGitPatchView), findsNothing);
    expect(
      find.text('Repository scope changed. Return to Source Control.'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });
}
