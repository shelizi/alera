import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final advertised in [false, true]) {
    test(
      'paged Git history negotiation and cursor validation ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var malformed = false;
        var acknowledged = true;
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
            final message = jsonDecode(raw as String) as Map<String, Object?>;
            final type = message['type'];
            if (type != 'mobile.hello' && type != 'mobile.workspaceGit.history') {
              return;
            }
            requests.add(message);
            final input = message['payload'] as Map;
            final next = input['cursor'] != null;
            final response = <String, Object?>{
              if (type == 'mobile.hello')
                'runtimeCapabilities': [
                  mobileWorkspaceGitHistoryCapability,
                  mobileWorkspaceGitBranchHistoryCapability,
                  if (advertised) mobileWorkspaceGitHistoryPagingCapability,
                ]
              else ...{
                'branch': 'main',
                'branchScope': input['branchScope'] ?? 'head',
                'paged': acknowledged,
                'selectedBranch': input['selectedBranch'],
                'commits': [
                  {
                    'id': next ? 'b' : 'a',
                    'parents': next ? [] : ['b'],
                  },
                ],
                'truncated': !next,
                if (!next)
                  'nextCursor': {
                    'offset': malformed ? 2 : 1,
                    'fingerprint': 'a' * 64,
                  },
              },
            };
            socket.add(
              jsonEncode({
                'id': message['id'],
                'ok': true,
                'payload': response,
              }),
            );
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        expect(client.supportsWorkspaceGitHistoryPaging, advertised);
        const selected = MobileGitSelectedBranch(
          name: 'origin/topic',
          remote: true,
        );
        Future<MobileWorkspaceGitHistory> first() =>
            client.loadWorkspaceGitHistoryPage(
              'ws',
              scope: MobileGitBranchScope.all,
              selectedBranch: selected,
              limit: 1,
            );
        if (!advertised) {
          final count = requests.length;
          await expectLater(first(), throwsUnsupportedError);
          expect(requests, hasLength(count));
          return;
        }
        malformed = true;
        await expectLater(first(), throwsStateError);
        malformed = false;
        acknowledged = false;
        await expectLater(first(), throwsStateError);
        acknowledged = true;
        final page = await first();
        expect(page.nextCursor!.offset, 1);
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'limit': 1,
          'branchScope': 'all',
          'paged': true,
          'selectedBranch': {'name': 'origin/topic', 'remote': true},
        });
        final last = await client.loadWorkspaceGitHistoryPage(
          'ws',
          scope: MobileGitBranchScope.all,
          selectedBranch: selected,
          cursor: page.nextCursor,
          limit: 1,
        );
        expect((requests.last['payload'] as Map)['cursor'], {
          'offset': 1,
          'fingerprint': 'a' * 64,
        });
        final combined = appendMobileGitHistoryPage(page, last);
        expect(combined.commits.map((commit) => commit.id), ['a', 'b']);
        expect(combined.nextCursor, isNull);
        expect(() => appendMobileGitHistoryPage(page, page), throwsStateError);
      },
    );
  }
}
