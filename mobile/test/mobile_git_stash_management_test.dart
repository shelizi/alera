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
Map<String, Object?> _wire({
  bool dirty = false,
  bool removed = false,
  bool duplicate = false,
}) => {
  'workspaceId': 'ws',
  'branch': 'main',
  'headOid': 'a' * 40,
  'trackedChanges': dirty,
  'operationInProgress': false,
  'items': [
    if (!removed) {'oid': _oid, 'message': 'Saved work'},
    if (duplicate) {'oid': _oid, 'message': 'Duplicate'},
  ],
  'truncated': false,
};

class _Client extends FakeTerminalClient
    implements
        MobileWorkspaceGitStashClient,
        MobileWorkspaceGitStashManageClient {
  MobileGitStashState state = MobileGitStashState.fromJson(_wire());
  bool confirmed = false;
  @override
  bool get supportsWorkspaceGitStash => true;
  @override
  bool get supportsWorkspaceGitStashManage => true;
  @override
  Future<MobileGitStashState> loadWorkspaceGitStashes(
    String workspaceId,
  ) async => state;
  @override
  Future<MobileGitStashState> saveWorkspaceGitStash(
    MobileGitStashState observed,
    String message,
  ) async => state;
  @override
  Future<MobileGitStashState> applyWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async => state;
  @override
  Future<MobileGitStashState> dropWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async {
    calls.add('drop $oid');
    state = MobileGitStashState.fromJson(
      _wire(dirty: observed.trackedChanges, removed: true),
    );
    return state;
  }

  @override
  Future<MobileGitStashPopResult> popWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async {
    calls.add('pop $oid');
    state = MobileGitStashState.fromJson(
      _wire(dirty: true, removed: confirmed),
    );
    return MobileGitStashPopResult(state: state, dropConfirmed: confirmed);
  }
}

void main() {
  testWidgets(
    'Pop requires confirmation and reports an unconfirmed removal; dirty Drop is allowed',
    (tester) async {
      final client = _Client();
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
      await tester.tap(find.byTooltip('More stash actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Pop'));
      await tester.pumpAndSettle();
      expect(client.calls, isNot(contains('pop $_oid')));
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(client.calls, isNot(contains('pop $_oid')));
      await tester.tap(find.byTooltip('More stash actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Pop'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Pop').last);
      await tester.pumpAndSettle();
      expect(client.calls, contains('pop $_oid'));
      expect(find.textContaining('removal not confirmed'), findsOneWidget);
      expect(find.text('Saved work'), findsOneWidget);
      await tester.tap(find.byTooltip('More stash actions'));
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<PopupMenuItem<bool>>(
              find.widgetWithText(PopupMenuItem<bool>, 'Pop'),
            )
            .enabled,
        false,
      );
      await tester.tap(find.text('Drop'));
      await tester.pumpAndSettle();
      expect(client.calls, isNot(contains('drop $_oid')));
      await tester.tap(find.text('Drop').last);
      await tester.pumpAndSettle();
      expect(client.calls, contains('drop $_oid'));
      expect(find.text('Stash dropped'), findsOneWidget);
      expect(find.text('Saved work'), findsNothing);
    },
  );

  test(
    'Pop/Drop RPC verifies capability, exact identity and partial success',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final requests = <Map<String, Object?>>[];
      bool wrong = false;
      bool dropConfirmed = false;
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
          final req = jsonDecode(raw as String) as Map<String, Object?>;
          requests.add(req);
          final result = switch (req['type']) {
            'mobile.hello' => <String, Object?>{
              'runtimeCapabilities': [
                mobileWorkspaceGitStashCapability,
                mobileWorkspaceGitStashManageCapability,
              ],
            },
            'mobile.workspaceGit.stashPop' => <String, Object?>{
              ..._wire(dirty: true, removed: dropConfirmed),
              'appliedOid': wrong ? 'c' * 40 : _oid,
              'dropConfirmed': dropConfirmed,
              if (dropConfirmed) 'removedOid': _oid,
            },
            'mobile.workspaceGit.stashDrop' => <String, Object?>{
              ..._wire(dirty: true, removed: true),
              'removedOid': wrong ? 'c' * 40 : _oid,
            },
            _ => <String, Object?>{},
          };
          socket.add(
            jsonEncode({'id': req['id'], 'ok': true, 'payload': result}),
          );
        });
      });
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      addTearDown(client.dispose);
      final clean = MobileGitStashState.fromJson(_wire());
      final dirty = MobileGitStashState.fromJson(_wire(dirty: true));
      final duplicate = MobileGitStashState.fromJson(_wire(duplicate: true));
      expect(client.supportsWorkspaceGitStashManage, false);
      await expectLater(
        client.dropWorkspaceGitStash(clean, _oid),
        throwsUnsupportedError,
      );
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      expect(client.supportsWorkspaceGitStashManage, true);
      final count = requests.length;
      await expectLater(
        client.popWorkspaceGitStash(dirty, _oid),
        throwsArgumentError,
      );
      await expectLater(
        client.dropWorkspaceGitStash(duplicate, _oid),
        throwsArgumentError,
      );
      expect(requests, hasLength(count));
      final partial = await client.popWorkspaceGitStash(clean, _oid);
      expect(partial.dropConfirmed, false);
      expect(partial.state.items.single.oid, _oid);
      expect(requests.last['payload'], {
        ...clean.toExpectedJson(),
        'stashOid': _oid,
        'confirmed': true,
      });
      wrong = true;
      await expectLater(
        client.popWorkspaceGitStash(clean, _oid),
        throwsStateError,
      );
      await expectLater(
        client.dropWorkspaceGitStash(dirty, _oid),
        throwsStateError,
      );
      wrong = false;
      dropConfirmed = true;
      final popped = await client.popWorkspaceGitStash(clean, _oid);
      expect(popped.dropConfirmed, true);
      expect(popped.state.items, isEmpty);
      expect((await client.dropWorkspaceGitStash(dirty, _oid)).items, isEmpty);
      expect(requests.last['payload'], {
        ...dirty.toExpectedJson(),
        'stashOid': _oid,
        'confirmed': true,
      });
    },
  );
}
