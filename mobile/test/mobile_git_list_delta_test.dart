import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_git_list_delta.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> row(String path, {bool staged = false}) => {
  'relativePath': path,
  'status': 'modified',
  'staged': staged,
  'unstaged': true,
  'untracked': false,
};

Map<String, Object?> status(
  List<Object?> rows, {
  String workspace = 'ws',
  bool detached = false,
}) => {
  'workspaceId': workspace,
  'projectId': 'p',
  'instanceId': 'i',
  'items': rows,
  'truncated': false,
  'detachedHead': detached,
  'checkoutSupported': true,
};

Map<String, Object?> branch(
  String name, {
  bool remote = false,
  bool protected = false,
}) => {
  'name': name,
  'oid': 'a' * 40,
  'protected': remote || protected,
  'merged': true,
  if (remote) 'remote': true,
};

Map<String, Object?> branches(List<Object?> local, List<Object?> remote) => {
  'workspaceId': 'ws',
  'projectId': 'p',
  'instanceId': 'i',
  'branch': 'main',
  'headOid': 'a' * 40,
  'operationInProgress': false,
  'truncated': false,
  'remoteTruncated': false,
  'remoteActions': true,
  'items': local,
  'remoteItems': remote,
};

Map<String, Object?> full(Map<String, Object?> value) => {
  ...value,
  'listSnapshot': MobileGitListDeltaCache.fingerprint(value),
};

Map<String, Object?> delta(
  Map<String, Object?> previous,
  Map<String, Object?> next,
  List<Object?> edits, {
  List<Object?>? remote,
}) {
  final result = full(next)
    ..remove('items')
    ..remove('remoteItems');
  result['listDelta'] = {
    'base': MobileGitListDeltaCache.fingerprint(previous),
    'items': edits,
    'remoteItems': ?remote,
  };
  return result;
}

void main() {
  test(
    'status add/change/remove preserves exact ordered rows and fresh metadata',
    () async {
      final cache = MobileGitListDeltaCache();
      final old = status([
        row('甲.dart'),
        row('b.dart'),
        row('c.dart'),
        row('d.dart'),
      ]);
      final next = status([
        row('甲.dart'),
        row('c.dart', staged: true),
        row('d.dart'),
        row('新增.dart'),
      ], detached: true);
      final requests = <Map<String, Object?>>[];
      Future<MobileWorkspaceGitStatus> read(Map<String, Object?> reply) =>
          cache.read('status', 'ws', (payload) async {
            requests.add(payload);
            return reply;
          }, MobileWorkspaceGitStatus.fromJson);
      await read(full(old));
      final changed = await read(
        delta(old, next, [
          [0, 1],
          row('c.dart', staged: true),
          [3, 1],
          row('新增.dart'),
        ]),
      );
      expect(changed.items.map((e) => e.relativePath), [
        '甲.dart',
        'c.dart',
        'd.dart',
        '新增.dart',
      ]);
      expect(changed.items[1].staged, isTrue);
      expect(changed.detachedHead, isTrue);
      expect(
        requests.last['knownListSnapshot'],
        MobileGitListDeltaCache.fingerprint(old),
      );
      final unchanged = await read(
        delta(next, next, [
          [0, 4],
        ]),
      );
      expect(
        unchanged.items.map((e) => e.relativePath),
        changed.items.map((e) => e.relativePath),
      );
      expect(
        requests.last['knownListSnapshot'],
        MobileGitListDeltaCache.fingerprint(next),
      );
    },
  );

  test(
    'branch local and remote inventories reconstruct independently',
    () async {
      final cache = MobileGitListDeltaCache();
      final old = branches(
        [branch('main', protected: true), branch('old')],
        [branch('origin/old', remote: true)],
      );
      final next = branches(
        [branch('main', protected: true), branch('new')],
        [branch('origin/new', remote: true)],
      );
      await cache.read(
        'branches',
        'ws',
        (_) async => full(old),
        MobileLocalBranchCatalog.fromJson,
      );
      final result = await cache.read(
        'branches',
        'ws',
        (_) async => delta(
          old,
          next,
          [
            [0, 1],
            branch('new'),
          ],
          remote: [branch('origin/new', remote: true)],
        ),
        MobileLocalBranchCatalog.fromJson,
      );
      expect(result.items.map((e) => e.name), ['main', 'new']);
      expect(result.remoteItems!.single.name, 'origin/new');
      expect(result.canMutate, isTrue);
    },
  );

  test('malformed, wrong base, overlap, missing field and digest mismatch fail closed', () async {
    final old = status([row('a'), row('b')]);
    for (final corrupt in <void Function(Map<String, Object?>)>[
      (r) => (r['listDelta'] as Map)['base'] = '0' * 64,
      (r) => (r['listDelta'] as Map)['items'] = [
        [0, 2],
        [0, 1],
      ],
      (r) => (r['listDelta'] as Map)['items'] = [
        [0, 3],
      ],
      (r) => (r['listDelta'] as Map).remove('items'),
      (r) => r['listSnapshot'] = '0' * 64,
      (r) => r['instanceId'] = 'replaced',
      (r) => r['checkoutSupported'] = false,
    ]) {
      final cache = MobileGitListDeltaCache();
      await cache.read(
        'status',
        'ws',
        (_) async => full(old),
        MobileWorkspaceGitStatus.fromJson,
      );
      final bad = delta(old, old, [
        [0, 2],
      ]);
      corrupt(bad);
      await expectLater(
        cache.read(
          'status',
          'ws',
          (_) async => bad,
          MobileWorkspaceGitStatus.fromJson,
        ),
        throwsStateError,
      );
      await cache.read('status', 'ws', (request) async {
        expect(request.containsKey('knownListSnapshot'), isFalse);
        return full(old);
      }, MobileWorkspaceGitStatus.fromJson);
    }
  });

  test('late responses cannot replace newer snapshot; workspace and expiration isolated', () async {
    var now = DateTime(2026, 12, 10);
    final cache = MobileGitListDeltaCache(now: () => now);
    final old = status([row('old')]);
    final fresh = status([row('fresh')]);
    final pending = Completer<Map<String, Object?>>();
    final a = cache.read(
      'status',
      'ws',
      (_) => pending.future,
      MobileWorkspaceGitStatus.fromJson,
    );
    await cache.read(
      'status',
      'ws',
      (_) async => full(fresh),
      MobileWorkspaceGitStatus.fromJson,
    );
    pending.complete(full(old));
    await a;
    await cache.read('status', 'ws', (request) async {
      expect(
        request['knownListSnapshot'],
        MobileGitListDeltaCache.fingerprint(fresh),
      );
      return full(fresh);
    }, MobileWorkspaceGitStatus.fromJson);
    await cache.read('status', 'other', (request) async {
      expect(request.containsKey('knownListSnapshot'), isFalse);
      return full(status([], workspace: 'other'));
    }, MobileWorkspaceGitStatus.fromJson);
    now = now.add(const Duration(minutes: 6));
    await cache.read('status', 'ws', (request) async {
      expect(request.containsKey('knownListSnapshot'), isFalse);
      return full(fresh);
    }, MobileWorkspaceGitStatus.fromJson);
  });

  for (final advertised in [true, false]) {
    test(
      'production WebSocket status and branch capability negotiation ($advertised)',
      () async {
        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        final sockets = <WebSocket>[];
        final requests = <Map<String, Object?>>[];
        final old = status([row('甲.dart'), row('b.dart')]);
        final next = status([row('甲.dart'), row('c.dart')], detached: true);
        final branchOld = branches(
          [branch('main', protected: true), branch('topic')],
          [branch('origin/topic', remote: true)],
        );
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
            final type = message['type'];
            final known = payload['knownListSnapshot'];
            Map<String, Object?> response;
            if (type == 'mobile.hello') {
              response = {
                'runtimeCapabilities': [
                  'mobileWorkspaceGitStatusV1',
                  'mobileWorkspaceGitBranchManageV1',
                  if (advertised) mobileGitListDeltaCapability,
                ],
              };
            } else if (type == 'mobile.workspaceGit.status') {
              requests.add(payload);
              response = !advertised
                  ? old
                  : known == null
                  ? full(old)
                  : delta(old, next, [
                      [0, 1],
                      row('c.dart'),
                    ]);
            } else if (type == 'mobile.workspaceGit.branchList') {
              requests.add(payload);
              response = !advertised
                  ? branchOld
                  : known == null
                  ? full(branchOld)
                  : delta(
                      branchOld,
                      branchOld,
                      [
                        [0, 2],
                      ],
                      remote: [
                        [0, 1],
                      ],
                    );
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
        await client.loadWorkspaceGitStatus('ws');
        final changed = await client.loadWorkspaceGitStatus('ws');
        await client.loadWorkspaceGitBranches('ws');
        final catalog = await client.loadWorkspaceGitBranches('ws');
        expect(catalog.items.last.name, 'topic');
        expect(
          changed.items.last.relativePath,
          advertised ? 'c.dart' : 'b.dart',
        );
        expect(requests[0].containsKey('listDeltaV1'), advertised);
        expect(requests[1].containsKey('knownListSnapshot'), advertised);
        expect(requests[2].containsKey('knownListSnapshot'), isFalse);
        expect(requests[3].containsKey('knownListSnapshot'), advertised);
      },
    );
  }
}
