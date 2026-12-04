import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

final _oid = 'b' * 40;
Map<String, Object?> _wire({bool tracked = true}) => {
  'workspaceId': 'ws',
  'branch': 'main',
  'headOid': 'a' * 40,
  'trackedChanges': tracked,
  'operationInProgress': false,
  'items': [
    {'oid': _oid, 'message': 'Saved work'},
  ],
  'truncated': false,
};

class _StashClient extends FakeTerminalClient
    implements MobileWorkspaceGitStashClient {
  MobileGitStashState state = MobileGitStashState.fromJson(_wire());
  @override
  bool get supportsWorkspaceGitStash => true;
  @override
  Future<MobileGitStashState> loadWorkspaceGitStashes(
    String workspaceId,
  ) async => state;
  @override
  Future<MobileGitStashState> saveWorkspaceGitStash(
    MobileGitStashState observed,
    String message,
  ) async {
    calls.add('save $message');
    state = MobileGitStashState.fromJson(_wire(tracked: false));
    return state;
  }

  @override
  Future<MobileGitStashState> applyWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async {
    calls.add('apply $oid');
    state = MobileGitStashState.fromJson(_wire());
    return state;
  }
}

void main() {
  testWidgets(
    'stash confirmation saves tracked changes and applies exact retained item',
    (tester) async {
      final client = _StashClient();
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: const MaterialApp(
            home: WorkspaceGitStashScreen(hostId: 'host', workspaceId: 'ws'),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byTooltip('Preview stash diff'), findsNothing);
      expect(
        tester
            .widget<TextButton>(find.widgetWithText(TextButton, 'Apply'))
            .onPressed,
        isNull,
      );
      await tester.enterText(find.byType(TextField), 'my stash');
      await tester.tap(find.text('Stash tracked changes'));
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('save ')), isEmpty);
      await tester.tap(find.text('Stash').last);
      await tester.pumpAndSettle();
      expect(client.calls, contains('save my stash'));
      expect(find.text('Tracked changes saved'), findsOneWidget);
      await tester.tap(find.text('Apply'));
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('apply ')), isEmpty);
      await tester.tap(find.text('Apply').last);
      await tester.pumpAndSettle();
      expect(client.calls, contains('apply $_oid'));
      expect(find.text('Stash applied; original retained'), findsOneWidget);
      expect(find.text('Saved work'), findsOneWidget);
    },
  );

  for (final supported in [false, true]) {
    test(
      'stash and batch RPC exact identity and capability ($supported)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        bool wrong = false;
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
              'mobile.workspaceGit.stageBatch',
              'mobile.workspaceGit.stashList',
              'mobile.workspaceGit.stashSave',
              'mobile.workspaceGit.stashApply',
            }.contains(type)) {
              return;
            }
            requests.add(msg);
            final payload = msg['payload'] as Map;
            final result = switch (type) {
              'mobile.hello' => <String, Object?>{
                'runtimeCapabilities': [
                  if (supported) ...[
                    mobileWorkspaceGitBatchCapability,
                    mobileWorkspaceGitStashCapability,
                  ],
                ],
              },
              'mobile.workspaceGit.stageBatch' => <String, Object?>{
                'workspaceId': 'ws',
                'relativePaths': wrong ? ['other'] : payload['relativePaths'],
                'staged': payload['stage'],
              },
              'mobile.workspaceGit.stashSave' => <String, Object?>{
                ..._wire(tracked: false),
                'savedOid': wrong ? 'c' * 40 : _oid,
              },
              'mobile.workspaceGit.stashApply' => <String, Object?>{
                ..._wire(),
                'appliedOid': wrong ? 'c' * 40 : _oid,
              },
              _ => _wire(),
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
            client.loadWorkspaceGitStashes('ws'),
            throwsUnsupportedError,
          );
          await expectLater(
            client.stageWorkspaceFiles(
              workspaceId: 'ws',
              relativePaths: ['a.txt'],
              stage: true,
            ),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        final observed = await client.loadWorkspaceGitStashes('ws');
        final count = requests.length;
        await expectLater(
          client.stageWorkspaceFiles(
            workspaceId: 'ws',
            relativePaths: ['a.txt', 'a.txt'],
            stage: true,
          ),
          throwsArgumentError,
        );
        await expectLater(
          client.applyWorkspaceGitStash(observed, _oid),
          throwsArgumentError,
        );
        expect(requests, hasLength(count));
        wrong = true;
        await expectLater(
          client.stageWorkspaceFiles(
            workspaceId: 'ws',
            relativePaths: ['a.txt', 'b.txt'],
            stage: true,
          ),
          throwsStateError,
        );
        await expectLater(
          client.saveWorkspaceGitStash(observed, ''),
          throwsStateError,
        );
        wrong = false;
        await client.stageWorkspaceFiles(
          workspaceId: 'ws',
          relativePaths: ['a.txt', 'b.txt'],
          stage: false,
        );
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'relativePaths': ['a.txt', 'b.txt'],
          'stage': false,
        });
        final saved = await client.saveWorkspaceGitStash(observed, '');
        expect(saved.trackedChanges, false);
        expect(requests.last['payload'], {
          ...observed.toExpectedJson(),
          'message': '',
        });
        wrong = true;
        await expectLater(
          client.applyWorkspaceGitStash(saved, _oid),
          throwsStateError,
        );
        wrong = false;
        final applied = await client.applyWorkspaceGitStash(saved, _oid);
        expect(applied.items.single.oid, _oid);
        expect(requests.last['payload'], {
          ...saved.toExpectedJson(),
          'stashOid': _oid,
        });
      },
    );
  }
}
