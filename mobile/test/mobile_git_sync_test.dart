import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_sync_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

Map<String, Object?> _wire({
  String? branch = 'main',
  String? head,
  String? remoteBranch = 'main',
  bool clean = true,
  int? ahead = 1,
  int? behind = 2,
}) => {
  'workspaceId': 'ws',
  'branch': branch,
  'headOid': head ?? 'a' * 40,
  'upstream': remoteBranch == null
      ? null
      : {'remote': 'origin', 'branch': remoteBranch},
  'ahead': ahead,
  'behind': behind,
  'clean': clean,
  'operationInProgress': false,
  'remotes': ['origin', 'backup'],
  'remoteBranches': [
    {'remote': 'origin', 'branch': 'main'},
    {'remote': 'origin', 'branch': 'release/next'},
  ],
  'remoteBranchesTruncated': false,
};

class _SyncClient extends FakeTerminalClient
    implements MobileWorkspaceGitSyncClient {
  MobileGitSyncState current = MobileGitSyncState.fromJson(_wire(clean: false));
  bool fail = false;
  @override
  bool get supportsWorkspaceGitSync => true;
  @override
  Future<MobileGitSyncState> loadWorkspaceGitSyncState(
    String workspaceId,
  ) async {
    calls.add('state $workspaceId');
    return current;
  }

  @override
  Future<MobileGitSyncState> syncWorkspaceGit(
    MobileGitSyncState observed,
    MobileGitSyncAction action, {
    required String remote,
    String? remoteBranch,
  }) async {
    calls.add('${action.wireName} $remote $remoteBranch ${observed.headOid}');
    if (fail) throw StateError('not confirmed');
    current = MobileGitSyncState.fromJson(
      _wire(
        clean: true,
        remoteBranch: remoteBranch ?? current.upstream?.branch,
      ),
    );
    return current;
  }
}

void main() {
  testWidgets(
    'sync screen shows tracked counts, guards dirty pull and requires explicit upstream/push confirmation',
    (tester) async {
      final client = _SyncClient();
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: const MaterialApp(
            home: WorkspaceGitSyncScreen(hostId: 'host', workspaceId: 'ws'),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('↑ 1 ahead · ↓ 2 behind'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, 'Pull (fast-forward only)'),
            )
            .onPressed,
        isNull,
      );
      await tester.ensureVisible(find.text('Fetch'));
      await tester.tap(find.text('Fetch'));
      await tester.pumpAndSettle();
      expect(client.calls, contains('fetch origin null ${'a' * 40}'));
      expect(find.text('Fetch completed'), findsOneWidget);
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, 'Pull (fast-forward only)'),
            )
            .onPressed,
        isNotNull,
      );
      await tester.ensureVisible(find.text('Set upstream'));
      await tester.tap(find.text('Set upstream'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'release');
      await tester.pumpAndSettle();
      expect(find.text('origin/release/next'), findsOneWidget);
      await tester.tap(find.text('origin/release/next'));
      await tester.pumpAndSettle();
      expect(
        client.calls.where((call) => call.startsWith('setUpstream ')),
        isEmpty,
      );
      await tester.tap(find.text('Set upstream').last);
      await tester.pumpAndSettle();
      expect(
        client.calls,
        contains('setUpstream origin release/next ${'a' * 40}'),
      );
      expect(find.text('origin/release/next'), findsOneWidget);
      await tester.ensureVisible(find.text('Push'));
      await tester.tap(find.text('Push'));
      await tester.pumpAndSettle();
      expect(client.calls.where((call) => call.startsWith('push ')), isEmpty);
      client.fail = true;
      await tester.tap(find.text('Push').last);
      await tester.pumpAndSettle();
      expect(find.textContaining('Push not confirmed'), findsOneWidget);
      expect(
        client.calls.where((call) => call.startsWith('push ')),
        hasLength(1),
      );
      expect(find.text('Push'), findsNothing);
      client.fail = false;
      await tester.tap(find.byTooltip('Refresh remote state'));
      await tester.pumpAndSettle();
      expect(find.text('origin/release/next'), findsOneWidget);
    },
  );

  for (final supported in [false, true]) {
    test(
      'Git sync RPC validates capability and exact action/branch/target ($supported)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        bool mismatch = false;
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
            if (!const {
              'mobile.hello',
              'mobile.workspaceGit.syncState',
              'mobile.workspaceGit.sync',
            }.contains(msg['type'])) {
              return;
            }
            requests.add(msg);
            final payload = msg['payload'] as Map;
            final result = msg['type'] == 'mobile.hello'
                ? <String, Object?>{
                    'runtimeCapabilities': [
                      if (supported) mobileWorkspaceGitSyncCapability,
                    ],
                  }
                : <String, Object?>{
                    ..._wire(
                      remoteBranch: payload['action'] == 'setUpstream'
                          ? payload['remoteBranch'] as String
                          : 'main',
                      head: payload['action'] == 'pull' ? 'b' * 40 : null,
                    ),
                    if (msg['type'] == 'mobile.workspaceGit.sync')
                      'action': payload['action'],
                    if (mismatch) 'workspaceId': 'other',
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
            client.loadWorkspaceGitSyncState('ws'),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        final state = await client.loadWorkspaceGitSyncState('ws');
        expect(state.ahead, 1);
        expect(state.behind, 2);
        expect(state.upstream!.label, 'origin/main');
        final count = requests.length;
        await expectLater(
          client.syncWorkspaceGit(
            state,
            .push,
            remote: 'other',
            remoteBranch: 'main',
          ),
          throwsArgumentError,
        );
        await expectLater(
          client.syncWorkspaceGit(
            state,
            .push,
            remote: 'origin',
            remoteBranch: 'other',
          ),
          throwsArgumentError,
        );
        expect(requests, hasLength(count));
        mismatch = true;
        await expectLater(
          client.syncWorkspaceGit(state, .fetch, remote: 'origin'),
          throwsStateError,
        );
        mismatch = false;
        final fetched = await client.syncWorkspaceGit(
          state,
          .fetch,
          remote: 'origin',
        );
        expect(fetched.headOid, state.headOid);
        expect(requests.last['payload'], {
          ...state.toExpectedJson(),
          'action': 'fetch',
          'remote': 'origin',
        });
        final pulled = await client.syncWorkspaceGit(
          state,
          .pull,
          remote: 'origin',
          remoteBranch: 'main',
        );
        expect(pulled.headOid, 'b' * 40);
        final tracked = await client.syncWorkspaceGit(
          state,
          .setUpstream,
          remote: 'origin',
          remoteBranch: 'release/next',
        );
        expect(tracked.upstream!.label, 'origin/release/next');
        expect(requests.last['payload'], {
          ...state.toExpectedJson(),
          'action': 'setUpstream',
          'remote': 'origin',
          'remoteBranch': 'release/next',
        });
      },
    );
  }
}
