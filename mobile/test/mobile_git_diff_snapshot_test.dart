import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_git_diff_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';

const path = 'src/檔案.dart';
const oldPatch = '@@ -1 +1 @@\n-old\n+新 😀\n';
const newPatch = '@@ -1 +1 @@\n-old\n+changed\n';
const oldToken =
    'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const newToken =
    'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';

Map<String, Object?> reply(
  String patch, {
  String token = oldToken,
  String workspace = 'ws',
  String instance = 'instance',
  String relativePath = path,
  String? area = 'unstaged',
  bool fullContext = false,
  bool truncated = false,
  bool unchanged = false,
}) => {
  'workspaceId': workspace,
  'projectId': 'project',
  'instanceId': instance,
  'relativePath': relativePath,
  'area': ?area,
  'fullContext': fullContext,
  'truncated': truncated,
  'patchSnapshot': token,
  'patchSha256': sha256.convert(utf8.encode(patch)).toString(),
  if (unchanged) 'patchUnchanged': true else 'patch': patch,
};

Future<MobileWorkspaceFileDiff> read(
  MobileGitDiffSnapshotCache cache,
  Future<Map<String, Object?>> Function(Map<String, Object?>) request, {
  String workspace = 'ws',
  String relativePath = path,
  String? area = 'unstaged',
  bool fullContext = false,
  bool enableDelta = false,
}) => cache.read(
  workspaceId: workspace,
  relativePath: relativePath,
  area: area,
  fullContext: fullContext,
  enableDelta: enableDelta,
  request: request,
);

Map<String, Object?> deltaReply(String patch, List<Object?> edits) =>
    reply(patch, token: newToken)
      ..remove('patch')
      ..['patchDelta'] = {'base': oldToken, 'edits': edits};

void main() {
  test(
    'changed patch reuses exact lines including CRLF, Unicode and final text',
    () async {
      const old = 'header\r\n重複\r\n重複\r\n😀\nremove\nlast';
      const fresh = 'header2\r\n重複\r\n重複\r\n😀\nnew\r\nlast';
      final cache = MobileGitDiffSnapshotCache();
      await read(cache, (request) async {
        expect(request['diffDeltaV1'], true);
        return reply(old);
      }, enableDelta: true);
      final result = await read(cache, (request) async {
        expect(request['knownPatchSnapshot'], oldToken);
        return deltaReply(fresh, [
          'header2\r\n',
          [1, 3],
          'new\r\n',
          [5, 1],
        ]);
      }, enableDelta: true);
      expect(result.patch, fresh);
      expect(
        await read(cache, (request) async {
          expect(request['knownPatchSnapshot'], newToken);
          return reply(fresh, token: newToken, unchanged: true);
        }, enableDelta: true),
        same(result),
      );
    },
  );

  test(
    'delta receipt rejects wrong base, scope, range, size and digest',
    () async {
      for (final corrupt in <void Function(Map<String, Object?>)>[
        (r) => (r['patchDelta'] as Map)['base'] = newToken,
        (r) => (r['patchDelta'] as Map)['edits'] = [
          [-1, 2],
        ],
        (r) => (r['patchDelta'] as Map)['edits'] = [
          [0, 900000000],
        ],
        (r) => (r['patchDelta'] as Map)['edits'] = [
          [0, 0],
        ],
        (r) => (r['patchDelta'] as Map)['edits'] = List.filled(257, [0, 1]),
        (r) => (r['patchDelta'] as Map)['edits'] = [
          [0, 1],
          'x' * (512 * 1024),
        ],
        (r) => (r['patchDelta'] as Map)['edits'] = [
          [0, 1],
          'x\n' * 16384,
        ],
        (r) => (r['patchDelta'] as Map)['edits'] = [newPatch],
        (r) => (r['patchDelta'] as Map)['edits'] = [
          [1, 2],
          '+changed\n',
        ],
        (r) => r['patchSha256'] = '0' * 64,
        (r) => r['patchSnapshot'] = oldToken,
        (r) => r['patch'] = newPatch,
        (r) => r['patchUnchanged'] = true,
        (r) => r['instanceId'] = 'replacement',
        (r) => r['projectId'] = 'replacement',
        (r) => r['area'] = 'staged',
        (r) => r['fullContext'] = true,
      ]) {
        final cache = MobileGitDiffSnapshotCache();
        await read(cache, (_) async => reply(oldPatch), enableDelta: true);
        final response = deltaReply(newPatch, [
          [0, 2],
          '+changed\n',
        ]);
        corrupt(response);
        await expectLater(
          read(cache, (_) async => response, enableDelta: true),
          throwsStateError,
        );
        await read(cache, (request) async {
          expect(request['knownPatchSnapshot'], isNull);
          return reply(newPatch, token: newToken);
        }, enableDelta: true);
      }
      final cache = MobileGitDiffSnapshotCache();
      await expectLater(
        read(
          cache,
          (_) async => deltaReply(newPatch, [
            [0, 2],
            '+changed\n',
          ]),
          enableDelta: true,
        ),
        throwsStateError,
      );
      await read(cache, (_) async => reply(oldPatch));
      await expectLater(
        read(
          cache,
          (_) async => deltaReply(newPatch, [
            [0, 2],
            '+changed\n',
          ]),
        ),
        throwsStateError,
      );
    },
  );

  test(
    'unchanged diff reuses exact object; changed bytes replace it',
    () async {
      final cache = MobileGitDiffSnapshotCache();
      final first = await read(cache, (request) async {
        expect(request['knownPatchSnapshot'], isNull);
        return reply(oldPatch);
      });
      final second = await read(cache, (request) async {
        expect(request['knownPatchSnapshot'], oldToken);
        return reply(oldPatch, unchanged: true);
      });
      expect(second, same(first));
      final changed = await read(cache, (request) async {
        expect(request['knownPatchSnapshot'], oldToken);
        return reply(newPatch, token: newToken);
      });
      expect(changed.patch, newPatch);
      expect(changed, isNot(same(first)));
      expect(
        await read(cache, (request) async {
          expect(request['knownPatchSnapshot'], newToken);
          return reply(newPatch, token: newToken, unchanged: true);
        }),
        same(changed),
      );
    },
  );

  test(
    'scope, expiry, oversized content and explicit clear isolate entries',
    () async {
      var now = DateTime(2026, 12, 10);
      final cache = MobileGitDiffSnapshotCache(now: () => now);
      await read(cache, (_) async => reply(oldPatch));
      Future<Map<String, Object?>> isolated(
        Map<String, Object?> request,
      ) async {
        expect(request['knownPatchSnapshot'], isNull);
        return reply(
          oldPatch,
          workspace: request['workspaceId'] as String,
          relativePath: request['relativePath'] as String,
          area: request['area'] as String?,
          fullContext: request['fullContext'] == true,
        );
      }

      await read(cache, isolated, area: 'staged');
      await read(cache, isolated, area: null);
      await read(cache, isolated, fullContext: true);
      await read(cache, isolated, workspace: 'other');
      await read(cache, isolated, relativePath: 'other.dart');
      now = now.add(const Duration(minutes: 5));
      await read(cache, isolated);
      cache.clear();
      await read(cache, isolated);
      await read(
        cache,
        (_) async => reply('x' * (1024 * 1024), token: newToken),
      );
      await read(cache, isolated);
    },
  );

  test(
    'malformed receipts and replacement workspace instance fail closed',
    () async {
      for (final corrupt in <void Function(Map<String, Object?>)>[
        (r) => r['patchSnapshot'] = newToken,
        (r) => r['patchSha256'] = '0' * 64,
        (r) => r['workspaceId'] = 'other',
        (r) => r['projectId'] = 'other',
        (r) => r['instanceId'] = 'other',
        (r) => r['relativePath'] = 'other.dart',
        (r) => r['area'] = 'staged',
        (r) => r['fullContext'] = true,
        (r) => r['truncated'] = true,
        (r) => r['patch'] = oldPatch,
        (r) => r['patchUnchanged'] = 'true',
      ]) {
        final cache = MobileGitDiffSnapshotCache();
        await read(cache, (_) async => reply(oldPatch));
        final bad = reply(oldPatch, unchanged: true);
        corrupt(bad);
        await expectLater(read(cache, (_) async => bad), throwsStateError);
        await read(cache, (request) async {
          expect(request['knownPatchSnapshot'], isNull);
          return reply(oldPatch);
        });
      }
      final cache = MobileGitDiffSnapshotCache();
      await expectLater(
        read(cache, (_) async => reply(oldPatch, unchanged: true)),
        throwsStateError,
      );
      await expectLater(
        read(cache, (_) async => reply(oldPatch)..['patch'] = 'tampered'),
        throwsStateError,
      );
    },
  );

  test(
    'late response and memory clear cannot replace newer snapshot',
    () async {
      final cache = MobileGitDiffSnapshotCache();
      final pending = Completer<Map<String, Object?>>();
      final late = read(cache, (_) => pending.future);
      await read(cache, (_) async => reply(newPatch, token: newToken));
      pending.complete(reply(oldPatch));
      await late;
      await read(cache, (request) async {
        expect(request['knownPatchSnapshot'], newToken);
        return reply(newPatch, token: newToken, unchanged: true);
      });
      final canceled = Completer<Map<String, Object?>>();
      final inFlight = read(cache, (_) => canceled.future);
      cache.clear();
      canceled.complete(reply(newPatch, token: newToken));
      await inFlight;
      await read(cache, (request) async {
        expect(request['knownPatchSnapshot'], isNull);
        return reply(oldPatch);
      });
    },
  );

  for (final version in [0, 1, 2]) {
    final advertised = version >= 1;
    final deltaAdvertised = version >= 2;
    test('production WebSocket diff capability version $version', () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final requests = <Map<String, Object?>>[];
      var content = oldPatch;
      var token = oldToken;
      addTearDown(() async {
        for (final socket in sockets) {
          await socket.close();
        }
        await server.close(force: true);
      });
      server.listen((incoming) async {
        final socket = await WebSocketTransformer.upgrade(incoming);
        sockets.add(socket);
        socket.listen((raw) {
          final message = jsonDecode(raw as String) as Map<String, Object?>;
          final payload = Map<String, Object?>.from(message['payload'] as Map);
          Map<String, Object?> response;
          if (message['type'] == 'mobile.hello') {
            response = {
              'runtimeCapabilities': [
                mobileWorkspaceFileDiffCapability,
                mobileWorkspaceGitDiffAreaCapability,
                mobileWorkspaceGitFullContextCapability,
                if (advertised) mobileGitDiffSnapshotCapability,
                if (deltaAdvertised) mobileGitDiffDeltaCapability,
              ],
            };
          } else if (message['type'] == 'mobile.workspaceFile.diff') {
            requests.add(payload);
            response = reply(
              content,
              token: token,
              area: payload['area'] as String?,
              fullContext: payload['fullContext'] == true,
              unchanged: advertised && payload['knownPatchSnapshot'] == token,
            );
            if (!advertised) {
              response.remove('patchSnapshot');
              response.remove('patchSha256');
            } else if (deltaAdvertised &&
                content == newPatch &&
                payload['diffDeltaV1'] == true &&
                payload['knownPatchSnapshot'] == oldToken) {
              response = deltaReply(newPatch, [
                [0, 2],
                '+changed\n',
              ]);
            }
          } else {
            return;
          }
          socket.add(
            jsonEncode({'id': message['id'], 'ok': true, 'payload': response}),
          );
        });
      });
      final client = await MobileRuntimeClient.connect(
        'ws://127.0.0.1:${server.port}',
      );
      addTearDown(client.dispose);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      Future<MobileWorkspaceFileDiff> area(MobileGitDiffArea area) =>
          client.diffWorkspaceFileArea(
            workspaceId: 'ws',
            relativePath: path,
            area: area,
          );
      final first = await area(MobileGitDiffArea.unstaged);
      final repeated = await area(MobileGitDiffArea.unstaged);
      if (advertised) expect(repeated, same(first));
      expect(repeated.patch, oldPatch);
      expect(requests[1]['knownPatchSnapshot'], advertised ? oldToken : null);
      content = newPatch;
      token = newToken;
      expect((await area(MobileGitDiffArea.unstaged)).patch, newPatch);
      expect(requests.last.containsKey('diffDeltaV1'), deltaAdvertised);
      await area(MobileGitDiffArea.staged);
      expect(requests.last['knownPatchSnapshot'], isNull);
      await client.diffWorkspaceFile(workspaceId: 'ws', relativePath: path);
      expect(requests.last['knownPatchSnapshot'], isNull);
      await client.diffWorkspaceFileFullContext(
        workspaceId: 'ws',
        relativePath: path,
      );
      expect(requests.last['knownPatchSnapshot'], isNull);
      expect(
        requests.every(
          (request) => request.containsKey('diffSnapshotV1') == advertised,
        ),
        isTrue,
      );
      expect(
        requests.every(
          (request) => request.containsKey('diffDeltaV1') == deltaAdvertised,
        ),
        isTrue,
      );
    });
  }
}
