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
        var conditionalMode = 'unchanged';
        var savedMode = 'ok';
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
                type != 'mobile.workspaceGit.history') {
              return;
            }
            requests.add(message);
            final input = message['payload'] as Map;
            final next = input['cursor'] != null;
            final saved = input['savedBranchRef'] != null;
            final conditional =
                input['knownSnapshot'] != null && conditionalMode != 'fallback';
            Map<String, Object?> snapshot(int count) => {
              'count': count,
              'rootsFingerprint': 'c' * 64,
              'fingerprint': (count == 1 ? 'd' : 'e') * 64,
            };
            final response = <String, Object?>{
              if (type == 'mobile.hello')
                'runtimeCapabilities': [
                  mobileWorkspaceGitHistoryCapability,
                  mobileWorkspaceGitBranchHistoryCapability,
                  if (advertised) mobileWorkspaceGitHistoryPagingCapability,
                  if (advertised) mobileWorkspaceGitSavedBranchHistoryCapability,
                ]
              else ...{
                'branch': 'main',
                'branchScope': saved && savedMode == 'wrongScope'
                    ? 'head'
                    : input['branchScope'] ?? 'head',
                'paged': acknowledged,
                'selectedBranch': saved
                    ? savedMode == 'missing'
                        ? null
                        : {
                            'name': savedMode == 'wrongBranch'
                                ? 'other/topic'
                                : 'origin/topic',
                            'remote': true,
                          }
                    : input['selectedBranch'],
                if (saved)
                  'refs': [
                    {
                      'name': 'origin/topic',
                      'remote': savedMode != 'wrongRef',
                      'commitId': savedMode == 'wrongTip' ? 'other' : 'a',
                    },
                    if (savedMode == 'extraRef')
                      {'name': 'main', 'remote': false, 'commitId': 'a'},
                  ],
                'commits': [
                  if (!conditional)
                    {
                      'id': next ? 'b' : 'a',
                      'parents': next ? [] : ['b'],
                    },
                ],
                'truncated': !next && !conditional,
                if (conditional) ...{
                  'unchanged': true,
                  'snapshot': conditionalMode == 'wrongProof'
                      ? snapshot(1)
                      : input['knownSnapshot'],
                } else if (conditionalMode != 'fallback')
                  'snapshot': snapshot(next ? 2 : 1),
                if (!next && !conditional)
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
        expect(client.supportsWorkspaceGitSavedBranchHistory, advertised);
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
          await expectLater(
            client.loadWorkspaceGitSavedBranchHistory('ws', 'origin/topic'),
            throwsUnsupportedError,
          );
          expect(requests, hasLength(count));
          return;
        }
        Future<MobileWorkspaceGitHistory> saved() =>
            client.loadWorkspaceGitSavedBranchHistory(
              'ws', 'refs/remotes/origin/topic', limit: 1,
            );
        final beforeSaved = requests.length;
        final savedPage = await saved();
        expect(requests.length, beforeSaved + 1);
        expect(savedPage.selectedBranch!.matches(selected), isTrue);
        expect(savedPage.commits.single.id, 'a');
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'limit': 1,
          'branchScope': 'all',
          'paged': true,
          'savedBranchRef': 'refs/remotes/origin/topic',
        });
        for (final mode in [
          'missing', 'wrongBranch', 'wrongRef', 'wrongTip',
          'extraRef', 'wrongScope',
        ]) {
          savedMode = mode;
          await expectLater(saved(), throwsStateError);
        }
        savedMode = 'ok';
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
        expect(combined.snapshot!.count, 2);
        final refreshed = await client.refreshWorkspaceGitHistorySnapshot(
          'ws',
          previous: combined,
          limit: 1,
        );
        expect(refreshed.commits, same(combined.commits));
        expect(refreshed.unchanged, isFalse);
        expect(refreshed.snapshot!.matches(combined.snapshot), isTrue);
        expect(
          (requests.last['payload'] as Map)['knownSnapshot'],
          combined.snapshot!.toJson(),
        );
        conditionalMode = 'wrongProof';
        await expectLater(
          client.refreshWorkspaceGitHistorySnapshot(
            'ws',
            previous: combined,
            limit: 1,
          ),
          throwsStateError,
        );
        // Legacy/changed Host returns an ordinary first page and no proof.
        conditionalMode = 'fallback';
        final fallback = await client.refreshWorkspaceGitHistorySnapshot(
          'ws',
          previous: combined,
          limit: 1,
        );
        expect(fallback.commits.map((commit) => commit.id), ['a']);
        expect(fallback.snapshot, isNull);
        expect(fallback.nextCursor!.offset, 1);
      },
    );
  }
}
