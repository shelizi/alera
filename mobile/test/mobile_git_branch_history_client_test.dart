import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  for (final advertised in [false, true]) {
    test(
      'branch scope negotiation and acknowledgement ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var acknowledge = false;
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
            if (type != 'mobile.hello' &&
                type != 'mobile.workspaceGit.history' &&
                type != 'mobile.workspaceGit.compare' &&
                type != 'mobile.workspaceGit.revisionPatch') {
              return;
            }
            requests.add(message);
            final input = message['payload'] as Map;
            final payload = <String, Object?>{
              if (type == 'mobile.hello')
                'runtimeCapabilities': [
                  mobileWorkspaceGitHistoryCapability,
                  mobileWorkspaceGitCompareCapability,
                  mobileWorkspaceGitFullContextCapability,
                  if (advertised) mobileWorkspaceGitBranchHistoryCapability,
                ]
              else if (type == 'mobile.workspaceGit.history') ...{
                'branch': 'main',
                'commits': [],
                if (acknowledge) 'branchScope': input['branchScope'],
                if (acknowledge)
                  'refs': [
                    {
                      'name': 'origin/topic',
                      'commitId': 'target',
                      'remote': true,
                    },
                  ],
                if (acknowledge) 'truncated': true,
              } else ...{
                'baseCommit': input['baseCommit'],
                'targetCommit': input['targetCommit'],
                if (type == 'mobile.workspaceGit.compare') 'items': [],
                if (type == 'mobile.workspaceGit.revisionPatch') ...{
                  'relativePath': input['relativePath'],
                  'patch': '@@ -1 +1 @@\n-old\n+new',
                  'fullContext': input['fullContext'] == true,
                },
                'truncated': false,
                if (acknowledge) 'includeBranches': true,
              },
            };
            socket.add(
              jsonEncode({'id': message['id'], 'ok': true, 'payload': payload}),
            );
          });
        });
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        expect(client.supportsWorkspaceGitBranchHistory, advertised);
        final ordinary = await client.loadWorkspaceGitHistory('ws');
        expect(ordinary.branchScope, 'head');
        expect(
          (requests.last['payload'] as Map).containsKey('branchScope'),
          false,
        );
        Future<MobileWorkspaceGitHistory> history() =>
            client.loadWorkspaceGitBranchHistory(
              'ws',
              scope: MobileGitBranchScope.remote,
            );
        Future<MobileWorkspaceGitComparison> compare() =>
            client.compareWorkspaceGitBranchCommits(
              workspaceId: 'ws',
              baseCommit: 'base',
              targetCommit: 'target',
            );
        Future<MobileWorkspaceGitRevisionPatch> patch() =>
            client.loadWorkspaceGitBranchRevisionPatch(
              workspaceId: 'ws',
              baseCommit: 'base',
              targetCommit: 'target',
              relativePath: 'notes.txt',
              fullContext: true,
            );
        if (!advertised) {
          final count = requests.length;
          await expectLater(history(), throwsUnsupportedError);
          await expectLater(compare(), throwsUnsupportedError);
          await expectLater(patch(), throwsUnsupportedError);
          expect(requests, hasLength(count));
          return;
        }
        await expectLater(history(), throwsStateError);
        await expectLater(compare(), throwsStateError);
        await expectLater(patch(), throwsStateError);
        acknowledge = true;
        final scoped = await history();
        expect(scoped.branchScope, 'remote');
        expect(scoped.refs.single.name, 'origin/topic');
        expect(scoped.refs.single.remote, true);
        expect(scoped.truncated, true);
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'limit': 60,
          'branchScope': 'remote',
        });
        expect((await compare()).includeBranches, true);
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'baseCommit': 'base',
          'targetCommit': 'target',
          'includeBranches': true,
        });
        final full = await patch();
        expect(full.includeBranches, true);
        expect(full.fullContext, true);
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'baseCommit': 'base',
          'targetCommit': 'target',
          'relativePath': 'notes.txt',
          'includeBranches': true,
          'fullContext': true,
        });
      },
    );
  }
}
