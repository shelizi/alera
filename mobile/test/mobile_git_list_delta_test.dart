import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_git_list_delta.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:crypto/crypto.dart';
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
    'exact unchanged status reuses immutable result after fresh Host read',
    () async {
      final cache = MobileGitListDeltaCache();
      final old = status(List.generate(200, (i) => row('file-$i')));
      final unchanged = delta(old, old, [
        [0, 200],
      ]);
      var requests = 0;
      final first = await cache.readStatus('ws', (_) async {
        requests++;
        return full(old);
      });
      expect(() => first.items.clear(), throwsUnsupportedError);
      for (var i = 0; i < 10; i++) {
        final next = await cache.readStatus('ws', (payload) async {
          requests++;
          expect(payload['knownListSnapshot'], unchanged['listSnapshot']);
          return unchanged;
        });
        expect(identical(next, first), isTrue);
        expect(identical(next.items, first.items), isTrue);
      }
      expect(requests, 11);
      final changed = status(old['items'] as List<Object?>, detached: true);
      final updated = await cache.readStatus(
        'ws',
        (_) async => delta(old, changed, [
          [0, 200],
        ]),
      );
      expect(identical(updated, first), isFalse);
      expect(updated.detachedHead, isTrue);
      final empty = status([]);
      final emptied = await cache.readStatus('ws', (_) async => full(empty));
      expect(
        identical(
          emptied,
          await cache.readStatus('ws', (_) async => delta(empty, empty, [])),
        ),
        isTrue,
      );
    },
  );

  test(
    'unchanged typed branch catalog preserves local and remote identities',
    () async {
      final cache = MobileGitListDeltaCache();
      final old = branches(
        [branch('main', protected: true), branch('topic')],
        [branch('origin/topic', remote: true)],
      );
      final first = await cache.readBranches('ws', (_) async => full(old));
      final next = await cache.readBranches(
        'ws',
        (_) async => delta(
          old,
          old,
          [
            [0, 2],
          ],
          remote: [
            [0, 1],
          ],
        ),
      );
      expect(identical(first, next), isTrue);
      expect(() => next.items.clear(), throwsUnsupportedError);
      expect(() => next.remoteItems!.clear(), throwsUnsupportedError);
      final changed = {...old, 'operationInProgress': true};
      final fresh = await cache.readBranches(
        'ws',
        (_) async => delta(
          old,
          changed,
          [
            [0, 2],
          ],
          remote: [
            [0, 1],
          ],
        ),
      );
      expect(identical(fresh, first), isFalse);
      expect(fresh.canMutate, isFalse);
    },
  );

  test(
    'same token does not bypass changed metadata or malformed replay',
    () async {
      final old = {
        ...status([row('a'), row('b')]),
        'extra': {
          'x': [1, -0.0, null],
        },
      };
      for (final corrupt in <void Function(Map<String, Object?>)>[
        (v) => v['checkoutSupported'] = false,
        (v) => v['instanceId'] = 'replacement',
        (v) => v['extra'] = {
          'x': [1.0, -0.0, null],
        },
        (v) => v['extra'] = {
          'x': [1, 0.0, null],
        },
        (v) => v['extra'] = {
          'x': [1, -0.0],
          'new': null,
        },
        (v) => (v['listDelta'] as Map)['items'] = [
          [1, 1],
          [0, 1],
        ],
        (v) => (v['listDelta'] as Map)['items'] = [
          [0.0, 2],
        ],
        (v) => (v['listDelta'] as Map)['items'] = [
          [0, 1],
          [0, 1],
        ],
        (v) => (v['listDelta'] as Map)['items'] = [
          [0, 3],
        ],
      ]) {
        final cache = MobileGitListDeltaCache();
        await cache.readStatus('ws', (_) async => full(old));
        final invalid = delta(old, old, [
          [0, 2],
        ]);
        corrupt(invalid);
        await expectLater(
          cache.readStatus('ws', (_) async => invalid),
          throwsStateError,
        );
        await cache.readStatus('ws', (payload) async {
          expect(payload.containsKey('knownListSnapshot'), isFalse);
          return full(old);
        });
      }
    },
  );

  test(
    'typed exact replay cannot replace a newer concurrent snapshot',
    () async {
      final cache = MobileGitListDeltaCache();
      final old = status([row('old')]);
      final fresh = status([row('fresh')]);
      final first = await cache.readStatus('ws', (_) async => full(old));
      final pending = Completer<Map<String, Object?>>();
      final slow = cache.readStatus('ws', (_) => pending.future);
      final current = await cache.readStatus('ws', (_) async => full(fresh));
      pending.complete(
        delta(old, old, [
          [0, 1],
        ]),
      );
      expect(identical(await slow, first), isTrue);
      final latest = await cache.readStatus('ws', (payload) async {
        expect(
          payload['knownListSnapshot'],
          MobileGitListDeltaCache.fingerprint(fresh),
        );
        return delta(fresh, fresh, [
          [0, 1],
        ]);
      });
      expect(identical(latest, current), isTrue);
    },
  );

  test('streamed snapshot fingerprint matches legacy UTF-8 canonical bytes', () {
    Object? legacyCanonical(Object? value) {
      if (value is Map) {
        final keys = value.keys.cast<String>().toList()..sort();
        return <String, Object?>{
          for (final key in keys) key: legacyCanonical(value[key]),
        };
      }
      if (value is List) return value.map(legacyCanonical).toList();
      return value;
    }

    final large = branches(
      List.generate(512, (i) => branch('feature/檔案/$i')),
      List.generate(512, (i) => branch('origin/檔案/$i', remote: true)),
    );
    for (final value in <Map<String, Object?>>[
      {},
      status([row('甲.dart')]),
      {
        'z': [true, null, 123, -1.5, 1e100, -0.0],
        'a': {'z': '檔案😀\n\t"\\\u0000', 'a': false},
        'large': '檔案😀' * 8192,
      },
      large,
    ]) {
      final bytes = utf8.encode(jsonEncode(legacyCanonical(value)));
      expect(
        MobileGitListDeltaCache.fingerprint(value),
        sha256.convert(bytes).toString(),
      );
    }
    final bytes = utf8.encode(jsonEncode(legacyCanonical(large))).length;
    stdout.writeln(
      '1024 branch rows: $bytes canonical UTF-8 bytes; 8192-byte streaming buffer',
    );
  });

  test(
    'wire snapshots stay private across mutable decoders and reused rows',
    () async {
      final cache = MobileGitListDeltaCache();
      final old = status([
        {
          ...row('a'),
          'extra': {
            'nested': [1, 2],
          },
        },
        row('b'),
      ]);
      final expected = jsonDecode(jsonEncode(old)) as Map<String, Object?>;
      final token = MobileGitListDeltaCache.fingerprint(expected);
      final first = await cache.read('status', 'ws', (_) async => full(old), (
        value,
      ) {
        final rows = value['items'] as List;
        (rows.first as Map)['relativePath'] = 'mutated-first';
        (((rows.first as Map)['extra'] as Map)['nested'] as List).add(3);
        return value;
      });
      (first['items'] as List).clear();
      final second = await cache.read(
        'status',
        'ws',
        (request) async {
          expect(request['knownListSnapshot'], token);
          return delta(expected, expected, [
            [0, 2],
          ]);
        },
        (value) {
          expect(value, expected);
          final rows = value['items'] as List;
          (rows.first as Map)['relativePath'] = 'mutated-second';
          (((rows.first as Map)['extra'] as Map)['nested'] as List).clear();
          return value;
        },
      );
      (second['items'] as List).clear();
      await cache.read(
        'status',
        'ws',
        (request) async {
          expect(request['knownListSnapshot'], token);
          return delta(expected, expected, [
            [0, 2],
          ]);
        },
        (value) {
          expect(value, expected);
          return value;
        },
      );
    },
  );

  test(
    'oversized snapshots and failed decoders never become delta bases',
    () async {
      final cache = MobileGitListDeltaCache();
      final old = status([row('a')]);
      final oversized = {...old, 'extra': '甲' * (400 * 1024)};
      await cache.read(
        'status',
        'ws',
        (_) async => full(oversized),
        (value) => value,
      );
      await expectLater(
        cache.read('status', 'ws', (request) async {
          expect(request.containsKey('knownListSnapshot'), isFalse);
          return full(old);
        }, (_) => throw StateError('decoder failed')),
        throwsStateError,
      );
      await cache.read('status', 'ws', (request) async {
        expect(request.containsKey('knownListSnapshot'), isFalse);
        return full(old);
      }, (value) => value);
    },
  );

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
                  if (advertised) mobileWorkspaceGitStatusBatchCapability,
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
        await client.loadWorkspaceGitStatus('ws', initial: true);
        final changed = await client.loadWorkspaceGitStatus('ws');
        await client.loadWorkspaceGitBranches('ws');
        final catalog = await client.loadWorkspaceGitBranches('ws');
        expect(catalog.items.last.name, 'topic');
        expect(
          changed.items.last.relativePath,
          advertised ? 'c.dart' : 'b.dart',
        );
        expect(requests[0].containsKey('listDeltaV1'), advertised);
        expect(requests[0]['initialStatusBatchV1'], advertised ? true : null);
        expect(requests[1].containsKey('initialStatusBatchV1'), isFalse);
        expect(requests[1].containsKey('knownListSnapshot'), advertised);
        expect(requests[2].containsKey('knownListSnapshot'), isFalse);
        expect(requests[3].containsKey('knownListSnapshot'), advertised);
      },
    );
  }
}
