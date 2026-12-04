import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_commit_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

final _preview = MobileGitCommitPreview(
  workspaceId: 'ws',
  branch: 'main',
  headOid: 'a' * 40,
  indexTreeOid: 'b' * 40,
  stagedFiles: 1,
  paths: const ['tracked.txt'],
);

class _CommitClient extends FakeTerminalClient
    implements MobileWorkspaceGitCommitClient {
  bool stale = false;
  @override
  bool get supportsWorkspaceGitCommit => true;
  @override
  Future<MobileGitCommitPreview> loadWorkspaceGitCommitPreview(
    String workspaceId,
  ) async {
    calls.add('preview $workspaceId');
    return _preview;
  }

  @override
  Future<MobileGitStagedPatch> loadWorkspaceGitStagedPatch(
    MobileGitCommitPreview preview,
    String path,
  ) async {
    calls.add('patch $path ${preview.indexTreeOid}');
    return const MobileGitStagedPatch(
      relativePath: 'tracked.txt',
      patch: '@@ -1 +1 @@\n-old\n+staged\n',
      truncated: false,
    );
  }

  @override
  Future<String> generateWorkspaceGitCommitMessage(
    MobileGitCommitPreview preview,
  ) async {
    calls.add('generate ${preview.indexTreeOid}');
    return 'Improve tracked file';
  }

  @override
  Future<String> commitWorkspaceGitStaged(
    MobileGitCommitPreview preview,
    String message,
  ) async {
    calls.add('commit $message ${preview.headOid} ${preview.indexTreeOid}');
    if (stale) {
      throw StateError('Index changed');
    }
    return 'c' * 40;
  }
}

void main() {
  testWidgets(
    'review staged patch, generate editable draft and commit only after confirmation',
    (tester) async {
      final client = _CommitClient();
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: TextButton(
                  onPressed: () => Navigator.of(context).push(
                    MaterialPageRoute<void>(
                      builder: (_) => const WorkspaceGitCommitScreen(
                        hostId: 'host',
                        workspaceId: 'ws',
                      ),
                    ),
                  ),
                  child: const Text('Open commit'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open commit'));
      await tester.pumpAndSettle();
      expect(find.text('main · 1 staged files'), findsOneWidget);
      await tester.ensureVisible(find.text('tracked.txt'));
      await tester.tap(find.text('tracked.txt'));
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<MobileGitPatchView>(find.byType(MobileGitPatchView))
            .patch,
        contains('+staged'),
      );
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Generate AI message'));
      await tester.tap(find.text('Generate AI message'));
      await tester.pumpAndSettle();
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller!.text,
        'Improve tracked file',
      );
      expect(client.calls.where((call) => call.startsWith('commit ')), isEmpty);
      await tester.enterText(find.byType(TextField), 'My reviewed message');
      await tester.ensureVisible(
        find.widgetWithText(FilledButton, 'Commit Staged'),
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Commit Staged'));
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('commit ')), isEmpty);
      client.stale = true;
      await tester.tap(find.text('Commit').last);
      await tester.pumpAndSettle();
      expect(
        client.calls.where((call) => call.startsWith('commit ')),
        hasLength(1),
      );
      expect(find.textContaining('Commit not confirmed'), findsOneWidget);
      expect(
        tester.widget<TextField>(find.byType(TextField)).controller!.text,
        'My reviewed message',
      );
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, 'Commit Staged'),
            )
            .onPressed,
        isNull,
      );
      await tester.tap(find.byTooltip('Refresh staged review'));
      await tester.pumpAndSettle();
      client.stale = false;
      await tester.ensureVisible(
        find.widgetWithText(FilledButton, 'Commit Staged'),
      );
      await tester.tap(find.widgetWithText(FilledButton, 'Commit Staged'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Commit').last);
      await tester.pumpAndSettle();
      expect(find.text('Open commit'), findsOneWidget);
      expect(find.text('Committed cccccccc'), findsOneWidget);
      expect(client.calls.where((call) => call.startsWith('commit ')), [
        'commit My reviewed message ${_preview.headOid} ${_preview.indexTreeOid}',
        'commit My reviewed message ${_preview.headOid} ${_preview.indexTreeOid}',
      ]);
    },
  );

  for (final supported in [false, true]) {
    test(
      'staged commit RPC uses exact snapshots and rejects wrong acknowledgements ($supported)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        String? wrongField;
        addTearDown(() async {
          for (final socket in sockets) {
            await socket.close();
          }
          await server.close(force: true);
        });
        server.listen((request) async {
          final socket = await WebSocketTransformer.upgrade(request);
          sockets.add(socket);
          socket.listen((raw) {
            final msg = jsonDecode(raw as String) as Map<String, Object?>;
            final type = msg['type'];
            if (!const {
              'mobile.hello',
              'mobile.workspaceGit.commitPreview',
              'mobile.workspaceGit.commitPatch',
              'mobile.workspaceGit.commitMessage',
              'mobile.workspaceGit.commit',
            }.contains(type)) {
              return;
            }
            requests.add(msg);
            final result = <String, Object?>{
              if (type == 'mobile.hello')
                'runtimeCapabilities': [
                  if (supported) mobileWorkspaceGitCommitCapability,
                ]
              else ...{
                'workspaceId': 'ws',
                'branch': 'main',
                'indexTreeOid': _preview.indexTreeOid,
                if (type == 'mobile.workspaceGit.commit') ...{
                  'parentOid': _preview.headOid,
                  'commitOid': 'c' * 40,
                } else
                  'headOid': _preview.headOid,
                if (type == 'mobile.workspaceGit.commitPreview') ...{
                  'stagedFiles': 1,
                  'paths': ['tracked.txt'],
                },
                if (type == 'mobile.workspaceGit.commitPatch') ...{
                  'relativePath': 'tracked.txt',
                  'patch': '+staged',
                  'truncated': false,
                },
                if (type == 'mobile.workspaceGit.commitMessage')
                  'text': 'Generated draft',
                ?wrongField: 'd' * 40,
              },
            };
            socket.add(
              jsonEncode({'id': msg['id'], 'ok': true, 'payload': result}),
            );
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        if (!supported) {
          final count = requests.length;
          await expectLater(
            client.loadWorkspaceGitCommitPreview('ws'),
            throwsUnsupportedError,
          );
          await expectLater(
            client.commitWorkspaceGitStaged(_preview, 'message'),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        final preview = await client.loadWorkspaceGitCommitPreview('ws');
        expect(preview.toExpectedJson(), _preview.toExpectedJson());
        expect(preview.paths, ['tracked.txt']);
        wrongField = 'indexTreeOid';
        await expectLater(
          client.loadWorkspaceGitStagedPatch(preview, 'tracked.txt'),
          throwsStateError,
        );
        await expectLater(
          client.generateWorkspaceGitCommitMessage(preview),
          throwsStateError,
        );
        await expectLater(
          client.commitWorkspaceGitStaged(preview, 'message'),
          throwsStateError,
        );
        wrongField = null;
        final count = requests.length;
        await expectLater(
          client.loadWorkspaceGitStagedPatch(preview, 'other.txt'),
          throwsArgumentError,
        );
        expect(requests, hasLength(count));
        expect(
          (await client.loadWorkspaceGitStagedPatch(
            preview,
            'tracked.txt',
          )).patch,
          '+staged',
        );
        expect(requests.last['payload'], {
          ...preview.toExpectedJson(),
          'relativePath': 'tracked.txt',
        });
        expect(
          await client.generateWorkspaceGitCommitMessage(preview),
          'Generated draft',
        );
        expect(requests.last['payload'], preview.toExpectedJson());
        expect(
          await client.commitWorkspaceGitStaged(preview, ' message '),
          'c' * 40,
        );
        expect(requests.last['payload'], {
          ...preview.toExpectedJson(),
          'message': 'message',
        });
      },
    );
  }
}
