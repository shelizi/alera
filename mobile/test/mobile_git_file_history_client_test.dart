import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

final first = 'a' * 40;
final parent = 'b' * 40;
final otherParent = 'c' * 40;

Map<String, Object?> wireRow(
  String id,
  List<String> parents,
  List<String?> changes,
) => {
  'id': id,
  'summary': 'file change',
  'message': 'Full message',
  'author': 'Test',
  'timestamp': 1700000000,
  'parents': parents,
  'changesAgainst': changes,
};

Map<String, Object?> wirePage({
  String path = 'src/main.dart',
  String instance = 'instance',
  List<Map<String, Object?>>? rows,
  Object? cursor,
}) => {
  'workspaceId': 'ws',
  'instanceId': instance,
  'relativePath': path,
  'scope': 'allBranches',
  'commits':
      rows ??
      [
        wireRow(first, [parent, otherParent], [otherParent]),
      ],
  'nextCursor': cursor,
  'limitReason': null,
};

MobileGitFileHistoryPage decode(
  Map<String, Object?> json, {
  MobileGitHistoryCursor? cursor,
}) => MobileGitFileHistoryPage.fromJson(
  json,
  workspaceId: 'ws',
  relativePath: 'src/main.dart',
  limit: 60,
  cursor: cursor,
);

void main() {
  test('file history receipts require exact path, real parents and unique commit IDs', () {
    final page = decode(wirePage());
    expect(page.commits.single.changesAgainst, [otherParent]);
    expect(() => decode(wirePage(path: 'other.dart')), throwsFormatException);
    expect(
      () => decode(
        wirePage(
          rows: [
            wireRow(first, [parent], ['d' * 40]),
          ],
        ),
      ),
      throwsFormatException,
    );
    expect(
      () => decode(
        wirePage(
          rows: [
            wireRow(first, [parent], [null]),
          ],
        ),
      ),
      throwsFormatException,
    );
    expect(
      () => decode(
        wirePage(
          rows: [
            wireRow(first, [], [null]),
            wireRow(first, [], [null]),
          ],
        ),
      ),
      throwsFormatException,
    );
    for (final path in [
      '../a',
      '/a',
      'src//a',
      'src/.git/config',
      'C:/a',
      'a\\b',
    ]) {
      expect(isMobileGitFileHistoryPath(path), isFalse);
    }
    final initial = decode(
      wirePage(cursor: {'offset': 1, 'fingerprint': 'e' * 64}),
    );
    final next = decode(
      wirePage(
        rows: [
          wireRow(parent, [], [null]),
        ],
      ),
      cursor: initial.nextCursor,
    );
    expect(initial.append(next).commits.map((e) => e.commit.id), [
      first,
      parent,
    ]);
    final wrong = decode(
      wirePage(
        instance: 'replacement',
        rows: [
          wireRow(parent, [], [null]),
        ],
      ),
      cursor: initial.nextCursor,
    );
    expect(() => initial.append(wrong), throwsStateError);
  });

  for (final advertised in [false, true]) {
    test(
      'file history negotiates capability and verifies exact patch ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        var wrongPath = false;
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
            if (!const {
              'mobile.hello',
              'mobile.workspaceGit.fileHistory',
              'mobile.workspaceGit.revisionPatch',
            }.contains(type)) {
              return;
            }
            requests.add(message);
            final input = message['payload'] as Map;
            final payload = switch (type) {
              'mobile.hello' => {
                'runtimeCapabilities': [
                  mobileWorkspaceGitBranchHistoryCapability,
                  mobileWorkspaceGitCompareCapability,
                  if (advertised) mobileWorkspaceGitFileHistoryCapability,
                ],
              },
              'mobile.workspaceGit.fileHistory' => wirePage(
                path: wrongPath
                    ? 'other.dart'
                    : input['relativePath'] as String,
              ),
              'mobile.workspaceGit.revisionPatch' => {
                'relativePath': wrongPath
                    ? 'other.dart'
                    : input['relativePath'],
                'targetCommit': input['targetCommit'],
                'baseCommit': input['baseCommit'],
                'includeBranches': true,
                'patch': '@@ -1 +1 @@\n-old\n+new',
                'truncated': false,
              },
              _ => <String, Object?>{},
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
        expect(client.supportsWorkspaceGitFileHistory, advertised);
        Future<MobileGitFileHistoryPage> history() => client
            .loadWorkspaceGitFileHistory('ws', relativePath: 'src/main.dart');
        Future<MobileWorkspaceGitRevisionPatch> patch() =>
            client.loadWorkspaceGitFileHistoryPatch(
              workspaceId: 'ws',
              relativePath: 'src/main.dart',
              baseCommit: otherParent,
              targetCommit: first,
            );
        if (!advertised) {
          final count = requests.length;
          await expectLater(history(), throwsUnsupportedError);
          await expectLater(patch(), throwsUnsupportedError);
          expect(requests.length, count);
          return;
        }
        expect((await history()).commits.single.changesAgainst, [otherParent]);
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'relativePath': 'src/main.dart',
          'limit': 60,
        });
        expect((await patch()).baseCommit, otherParent);
        expect(requests.last['payload'], {
          'workspaceId': 'ws',
          'relativePath': 'src/main.dart',
          'baseCommit': otherParent,
          'targetCommit': first,
          'includeBranches': true,
        });
        wrongPath = true;
        await expectLater(history(), throwsFormatException);
        await expectLater(patch(), throwsStateError);
      },
    );
  }
}
