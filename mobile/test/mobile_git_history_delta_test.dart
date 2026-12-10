import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_git_history_delta.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

final a = 'a' * 40;
final b = 'b' * 40;
final c = 'c' * 40;
final d = 'd' * 40;
final e = 'e' * 40;
Map<String, Object?> commit(String id, List<String> parents) => {
  'id': id,
  'summary': 'Commit ${id[0]}',
  'message': 'message',
  'author': 'Test',
  'timestamp': 1,
  'parents': parents,
};
MobileGitHistorySnapshot proof(int count, {bool newer = false}) =>
    MobileGitHistorySnapshot(
      count: count,
      rootsFingerprint: (newer ? '2' : '1') * 64,
      fingerprint: (newer ? '4' : '3') * 64,
    );
Map<String, Object?> history(
  List<Object?> rows,
  MobileGitHistorySnapshot snapshot, {
  bool truncated = true,
  bool checkout = true,
}) => {
  'branch': 'main',
  'branchScope': 'all',
  'paged': true,
  'selectedBranch': {'name': 'origin/topic', 'remote': true},
  'commits': rows,
  'truncated': truncated,
  'checkoutSupported': checkout,
  'snapshot': snapshot.toJson(),
  if (truncated && snapshot.count < 1000)
    'nextCursor': {'offset': snapshot.count, 'fingerprint': '5' * 64},
};
final old = MobileWorkspaceGitHistory.fromJson(
  history([
    commit(a, [b]),
    commit(b, [c]),
  ], proof(2)),
);

Map<String, Object?> receipt(
  List<Object?> edits,
  List<String> ids, {
  bool truncated = true,
  bool checkout = false,
  MobileGitHistorySnapshot? base,
}) {
  final next = proof(ids.length, newer: true);
  return {
    ...history([], next, truncated: truncated, checkout: checkout),
    'historyDelta': {
      'base': (base ?? old.snapshot!).toJson(),
      'rows': edits,
      'orderFingerprint': mobileGitHistoryOrderFingerprint(
        next,
        truncated,
        ids,
      ),
    },
  };
}

void main() {
  test('prepend retains entire loaded depth and fresh cursor/metadata', () {
    final fresh = applyMobileGitHistoryDelta(
      old,
      receipt(
        [
          commit(d, [a]),
          [0, 2],
        ],
        [d, a, b],
      ),
      limit: 1,
    );
    expect(fresh.commits.map((row) => row.id), [d, a, b]);
    expect(fresh.commits[1], same(old.commits[0]));
    expect(fresh.commits[2], same(old.commits[1]));
    expect(fresh.nextCursor!.offset, 3);
    expect(fresh.checkoutSupported, isFalse);
    expect(fresh.snapshot!.count, 3);
    expect(fresh.truncated, isTrue);
    final tail = MobileWorkspaceGitHistory.fromJson(
      history([commit(c, [])], proof(4, newer: true), truncated: false),
    );
    expect(
      appendMobileGitHistoryPage(fresh, tail).commits.map((row) => row.id),
      [d, a, b, c],
    );
  });

  test('removed and reordered rows do not survive a fresh traversal', () {
    final fresh = applyMobileGitHistoryDelta(
      old,
      receipt(
        [
          [1, 1],
          commit(e, []),
        ],
        [b, e],
        truncated: false,
      ),
      limit: 1,
    );
    expect(fresh.commits.map((row) => row.id), [b, e]);
    expect(fresh.commits.first, same(old.commits[1]));
    expect(fresh.nextCursor, isNull);
    final reversed = applyMobileGitHistoryDelta(
      old,
      receipt(
        [
          [1, 1],
          [0, 1],
        ],
        [b, a],
      ),
      limit: 1,
    );
    expect(reversed.commits.map((row) => row.id), [b, a]);
  });

  test(
    'invalid base, overlapping ranges, scope, proof or cursor fail closed',
    () {
      for (final corrupt in <void Function(Map<String, Object?>)>[
        (r) => (r['historyDelta'] as Map)['base'] = proof(1).toJson(),
        (r) => (r['historyDelta'] as Map)['rows'] = [
          [0, 2],
          [1, 1],
        ],
        (r) => (r['historyDelta'] as Map)['rows'] = [
          [0, 3],
        ],
        (r) => (r['historyDelta'] as Map)['rows'] = [
          [-1, 2],
          commit(d, [a]),
        ],
        (r) => (r['historyDelta'] as Map)['rows'] = [
          commit(a, [b]),
          [0, 2],
        ],
        (r) => (r['historyDelta'] as Map)['rows'] = [
          commit(d, [a]),
          [1, 1],
          [0, 1],
        ],
        (r) => (r['historyDelta'] as Map)['orderFingerprint'] = '0' * 64,
        (r) => r['branchScope'] = 'head',
        (r) => r['snapshot'] = proof(3).toJson(),
        (r) => r['nextCursor'] = {'offset': 2, 'fingerprint': '5' * 64},
        (r) => r['nextCursor'] = null,
        (r) => r['commits'] = [
          commit(d, [a]),
        ],
        (r) => r['unchanged'] = true,
      ]) {
        final result = receipt(
          [
            commit(d, [a]),
            [0, 2],
          ],
          [d, a, b],
        );
        corrupt(result);
        expect(
          () => applyMobileGitHistoryDelta(old, result, limit: 1),
          throwsStateError,
        );
      }
    },
  );

  for (final advertised in [true, false]) {
    test(
      'real mobile WebSocket history delta negotiation ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final payloads = <Map<String, Object?>>[];
        var fallback = false;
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
            final payload = Map<String, Object?>.from(
              message['payload'] as Map,
            );
            Map<String, Object?> response;
            if (message['type'] == 'mobile.hello') {
              response = {
                'runtimeCapabilities': [
                  mobileWorkspaceGitHistoryCapability,
                  mobileWorkspaceGitBranchHistoryCapability,
                  mobileWorkspaceGitHistoryPagingCapability,
                  if (advertised) mobileGitHistoryDeltaCapability,
                ],
              };
            } else if (message['type'] == 'mobile.workspaceGit.history') {
              payloads.add(payload);
              response = payload.containsKey('knownSnapshot')
                  ? advertised && !fallback
                        ? receipt(
                            [
                              commit(d, [a]),
                              [0, 2],
                            ],
                            [d, a, b],
                          )
                        : history(
                            [commit(e, [])],
                            proof(1, newer: true),
                            truncated: false,
                          )
                  : payload.containsKey('cursor')
                  ? history([
                      commit(b, [c]),
                    ], proof(2))
                  : history([
                      commit(a, [b]),
                    ], proof(1));
            } else {
              return;
            }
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
          'ws://127.0.0.1:${server.port}',
        );
        addTearDown(client.dispose);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        const branch = MobileGitSelectedBranch(
          name: 'origin/topic',
          remote: true,
        );
        final first = await client.loadWorkspaceGitHistoryPage(
          'ws',
          scope: MobileGitBranchScope.all,
          selectedBranch: branch,
          limit: 1,
        );
        final second = await client.loadWorkspaceGitHistoryPage(
          'ws',
          scope: MobileGitBranchScope.all,
          selectedBranch: branch,
          cursor: first.nextCursor,
          limit: 1,
        );
        final loaded = appendMobileGitHistoryPage(first, second);
        final refreshed = await client.refreshWorkspaceGitHistorySnapshot(
          'ws',
          previous: loaded,
          limit: 1,
        );
        expect(
          refreshed.commits.map((row) => row.id),
          advertised ? [d, a, b] : [e],
        );
        if (advertised) expect(refreshed.commits[1], same(loaded.commits[0]));
        expect(
          payloads.every((p) => p.containsKey('historyDeltaV1') == advertised),
          isTrue,
        );
        expect(payloads.last['knownSnapshot'], loaded.snapshot!.toJson());
        fallback = true;
        final rewritten = await client.refreshWorkspaceGitHistorySnapshot(
          'ws',
          previous: refreshed,
          limit: 1,
        );
        expect(rewritten.commits.map((row) => row.id), [e]);
        expect(rewritten.nextCursor, isNull);
      },
    );
  }
}
