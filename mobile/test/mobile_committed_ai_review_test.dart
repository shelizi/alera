import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/runtime/application/mobile_committed_review_cache.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/runtime/infra/relay_crypto.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/relay_runtime_gateway.dart';

final base = 'a' * 40;
final target = 'b' * 40;
final selection = MobileCommittedAiReviewSelection(
  workspaceId: 'ws',
  baseCommit: base,
  targetCommit: target,
  relativePath: 'src/main.rs',
  kind: MobileCommittedAiReviewKind.codeReview,
  includeBranches: true,
);

Map<String, Object?> receipt() => {
  ...selection.toPayload(),
  'instanceId': 'instance',
  'selectedTag': null,
  'diffSha256': 'c' * 64,
  'reviewToken': 'd' * 64,
  'rawBytes': 2048,
  'fileCount': 1,
  'chunkCount': 1,
  'skippedChunks': 0,
  'agent': 'claude',
  'model': 'sonnet',
  'reasoning': 'low',
  'timeoutSeconds': 120,
};

const generationToken = '01234567-89ab-4def-8123-456789abcdef';

Map<String, Object?> finding() => {
  'severity': 'high',
  'anchor': {
    'row': 6,
    'path': 'src/main.rs',
    'line': 1,
    'side': 'after',
    'evidence': 'return 1;',
  },
  'title': 'Unexpected return',
  'explanation': 'Caller requires zero',
  'suggestion': 'Return zero',
};
Map<String, Object?> generated() => {
  'requestToken': generationToken,
  'preparation': receipt(),
  'result': {
    'summaries': ['Updated return'],
    'findings': [finding()],
    'skippedChunks': 0,
  },
};

void main() {
  test(
    'encrypted loopback Relay reopens only the confirmed review scope',
    () async {
      var prepares = 0;
      var runs = 0;
      var settingsToken = 'd' * 64;
      final gateway = await RelayRuntimeGateway.start(
        runtimeCapabilities: [
          mobileCommittedAiReviewPreparationCapability,
          mobileCommittedAiReviewCapability,
        ],
        onRequest: (type, payload) {
          switch (type) {
            case 'mobile.workspaceGit.aiReviewPrepare':
              prepares++;
              expect(payload, selection.toPayload());
              return receipt()..['reviewToken'] = settingsToken;
            case 'mobile.workspaceGit.aiReviewGenerate':
              runs++;
              expect(payload, {
                'selection': selection.toPayload(),
                'reviewToken': settingsToken,
                'requestToken': generationToken,
                'confirmed': true,
              });
              return generated();
            default:
              return null;
          }
        },
      );
      addTearDown(gateway.dispose);
      final identity = await RelayIdentityKeyPair.generate();
      final client = await MobileRuntimeClient.connectRelay(
        grant: CloudRelayGrant(
          grant: 'loopback-review-fixture',
          relayUrl: gateway.relayUrl,
          expiresIn: 120,
          accountId: 'fixture-account',
          runtimeId: gateway.runtimeId,
          clientId: 'fixture-phone',
          clientKind: 'mobile',
          clientKeyVersion: 1,
          clientPublicKey: base64UrlNoPadding(identity.publicBytes),
          runtimePublicKey: gateway.runtimePublicKey,
        ),
        identity: identity,
      );
      addTearDown(client.dispose);
      await client.authenticateRelay();
      final cache = MobileCommittedReviewCache.forClient(client);
      final first = await client.prepareCommittedAiReview(selection);
      expect(cache.recall(first, 'en'), isNull);
      expect(runs, 0);
      final result = await client.generateCommittedAiReview(
        first,
        requestToken: generationToken,
        confirmed: true,
      ) as MobileCodeReviewResult;
      expect(result.findings.single.path, 'src/main.rs');
      cache.remember(first, 'en', result);
      expect(
        cache.recall(await client.prepareCommittedAiReview(selection), 'en'),
        same(result),
      );
      settingsToken = 'e' * 64;
      expect(
        cache.recall(await client.prepareCommittedAiReview(selection), 'en'),
        isNull,
      );
      expect(prepares, 3);
      expect(runs, 1);
    },
  );

  test(
    'generation validates exact preparation, result scope and evidence fields',
    () {
      final preparation = MobileCommittedAiReviewPreparation.parse(
        receipt(),
        selection,
      );
      final result = MobileCommittedAiReviewResult.parse(
        generated(),
        preparation,
        generationToken,
      ) as MobileCodeReviewResult;
      expect(result.findings.single.path, 'src/main.rs');
      expect(result.findings.single.line, 1);
      expect(result.findings.single.evidence, 'return 1;');
      for (final field in [
        'reviewToken',
        'diffSha256',
        'model',
        'instanceId',
        'targetCommit',
      ]) {
        final bad = generated();
        (bad['preparation'] as Map)[field] = 'changed';
        expect(
          () => MobileCommittedAiReviewResult.parse(
            bad,
            preparation,
            generationToken,
          ),
          throwsFormatException,
        );
      }
      for (final bad in [
        generated()..['requestToken'] = newMobileCommittedAiReviewToken(),
        generated()
          ..['result'] = {'summaries': [], 'findings': [], 'skippedChunks': 0},
        generated()
          ..['result'] = {
            'summaries': ['ok'],
            'findings': [finding(), finding()],
            'skippedChunks': 0,
          },
        generated()
          ..['result'] = {
            'summaries': ['ok'],
            'findings': [
              finding()
                ..['anchor'] = {
                  'row': 1,
                  'path': 'other.rs',
                  'line': 1,
                  'side': 'after',
                  'evidence': 'x',
                },
            ],
            'skippedChunks': 0,
          },
        generated()
          ..['result'] = {
            'summaries': ['x' * maxMobileCommittedAiReviewResultBytes],
            'findings': [],
            'skippedChunks': 0,
          },
      ]) {
        expect(
          () => MobileCommittedAiReviewResult.parse(
            bad,
            preparation,
            generationToken,
          ),
          throwsFormatException,
        );
      }
    },
  );

  test(
    'Reading Diff result is display-only with bounded retained line count',
    () {
      final reading = MobileCommittedAiReviewSelection(
        workspaceId: 'ws',
        baseCommit: base,
        targetCommit: target,
        kind: MobileCommittedAiReviewKind.readingDiff,
        relativePath: 'src/main.rs',
        includeBranches: true,
      );
      final metadata = receipt()..['kind'] = 'readingDiff';
      final preparation = MobileCommittedAiReviewPreparation.parse(
        metadata,
        reading,
      );
      final value = <String, Object?>{
        'requestToken': generationToken,
        'preparation': metadata,
        'result': {
          'summary': 'Updated',
          'readingDiff': '-old\n+new\n',
          'changedLines': 2,
          'retainedChangedLines': 2,
        },
      };
      final result = MobileCommittedAiReviewResult.parse(
        value,
        preparation,
        generationToken,
      ) as MobileReadingDiffResult;
      expect(result.retainedChangedLines, 2);
      (value['result'] as Map)['retainedChangedLines'] = 3;
      expect(
        () => MobileCommittedAiReviewResult.parse(
          value,
          preparation,
          generationToken,
        ),
        throwsFormatException,
      );
    },
  );

  test(
    'progress and UUID validation reject wrong run and impossible counters',
    () {
      final progress = {
        'requestToken': generationToken,
        'active': true,
        'phase': 'generating',
        'completedChunks': 1,
        'totalChunks': 2,
      };
      expect(
        MobileCommittedAiReviewProgress.parse(
          progress,
          generationToken,
        ).completedChunks,
        1,
      );
      for (final entry in {
        'requestToken': 'bad',
        'completedChunks': 3,
        'totalChunks': 65,
        'phase': 'idle',
        'active': false,
      }.entries) {
        expect(
          () => MobileCommittedAiReviewProgress.parse({
            ...progress,
            entry.key: entry.value,
          }, generationToken),
          throwsFormatException,
        );
      }
      expect(
        List.generate(
          20,
          (_) => newMobileCommittedAiReviewToken(),
        ).every(validMobileCommittedAiReviewToken),
        isTrue,
      );
    },
  );

  test('only immutable commit selection and portable paths are sent', () {
    expect(selection.toPayload(), {
      'workspaceId': 'ws',
      'baseCommit': base,
      'targetCommit': target,
      'relativePath': 'src/main.rs',
      'includeBranches': true,
      'kind': 'codeReview',
    });
    for (final path in ['../outside', 'C:/a', '.git/config', 'a\\b']) {
      final bad = MobileCommittedAiReviewSelection(
        workspaceId: 'ws',
        baseCommit: base,
        targetCommit: target,
        relativePath: path,
        kind: MobileCommittedAiReviewKind.readingDiff,
      );
      expect(bad.toPayload, throwsFormatException);
    }
    for (final commit in ['HEAD', base, 'a' * 39, 'G' * 40]) {
      expect(
        MobileCommittedAiReviewSelection(
          workspaceId: 'ws',
          baseCommit: base,
          targetCommit: commit,
          kind: MobileCommittedAiReviewKind.codeReview,
        ).toPayload,
        throwsFormatException,
      );
    }
  });

  test('preparation binds every selection field, metadata and bounds', () {
    final prepared = MobileCommittedAiReviewPreparation.parse(
      receipt(),
      selection,
    );
    expect(prepared.agent, 'claude');
    expect(prepared.rawBytes, 2048);
    expect(prepared.reviewToken, 'd' * 64);
    final wrong = <String, Object?>{
      'workspaceId': 'other',
      'instanceId': '',
      'baseCommit': target,
      'targetCommit': base,
      'relativePath': 'other.rs',
      'includeBranches': false,
      'kind': 'readingDiff',
      'reviewToken': 'bad',
      'diffSha256': 'bad',
      'rawBytes': 4 * 1024 * 1024 + 1,
      'fileCount': 201,
      'chunkCount': 65,
      'skippedChunks': 64,
      'agent': 'custom',
      'model': '--dangerous option',
      'reasoning': '--unknown',
      'timeoutSeconds': 601,
      'prompt': 'unreviewed source',
    };
    for (final entry in wrong.entries) {
      expect(
        () => MobileCommittedAiReviewPreparation.parse(
          receipt()..[entry.key] = entry.value,
          selection,
        ),
        throwsFormatException,
        reason: entry.key,
      );
    }
  });

  test('tag identity is pinned to the visible tag and peeled commit', () {
    final tag = MobileGitSelectedTag(
      name: 'v1',
      objectOid: base,
      commitOid: target,
    );
    final tagged = MobileCommittedAiReviewSelection(
      workspaceId: selection.workspaceId,
      baseCommit: base,
      targetCommit: target,
      relativePath: selection.relativePath,
      includeBranches: true,
      selectedTag: tag,
      kind: selection.kind,
    );
    final response = receipt()..['selectedTag'] = tag.toJson();
    expect(
      MobileCommittedAiReviewPreparation.parse(
        response,
        tagged,
      ).selection.selectedTag!.matches(tag),
      isTrue,
    );
    expect(
      () => MobileCommittedAiReviewPreparation.parse(response, selection),
      throwsFormatException,
    );
    (response['selectedTag'] as Map)['commitOid'] = base;
    expect(
      () => MobileCommittedAiReviewPreparation.parse(response, tagged),
      throwsFormatException,
    );
  });

  test('authenticated WebSocket prepares only on capable Hosts', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final clients = <MobileRuntimeClient>[];
    final requests = <Map<String, Object?>>[];
    var supported = true;
    var wrong = false;
    var closing = false;
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        if (closing) return;
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        final type = message['type'];
        final result = switch (type) {
          'mobile.hello' => {
            'runtimeCapabilities': [
              if (supported) mobileCommittedAiReviewPreparationCapability,
            ],
          },
          'mobile.workspaceGit.aiReviewPrepare' =>
            (receipt()..['workspaceId'] = wrong ? 'other' : 'ws'),
          _ => <String, Object?>{},
        };
        if (type == 'mobile.workspaceGit.aiReviewPrepare') {
          requests.add((message['payload'] as Map).cast<String, Object?>());
        }
        if (message['id'] != null && socket.readyState == WebSocket.open) {
          socket.add(
            jsonEncode({'id': message['id'], 'ok': true, 'payload': result}),
          );
        }
      });
    });
    addTearDown(() async {
      closing = true;
      for (final client in clients) {
        await client.dispose();
      }
      for (final socket in sockets) {
        await socket.close();
      }
      await server.close(force: true);
    });
    Future<MobileRuntimeClient> connect() async {
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      clients.add(client);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      return client;
    }

    final client = await connect();
    expect(client.supportsCommittedAiReviewPreparation, isTrue);
    expect((await client.prepareCommittedAiReview(selection)).fileCount, 1);
    expect(requests.single, selection.toPayload());
    wrong = true;
    await expectLater(
      client.prepareCommittedAiReview(selection),
      throwsFormatException,
    );
    supported = false;
    final older = await connect();
    expect(older.supportsCommittedAiReviewPreparation, isFalse);
    await expectLater(
      older.prepareCommittedAiReview(selection),
      throwsUnsupportedError,
    );
    expect(requests.length, 2);
  });

  test('WebSocket generation needs confirmation and full capability; progress and cancel are run-bound', () async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final sockets = <WebSocket>[];
    final clients = <MobileRuntimeClient>[];
    final calls = <(String, Map<String, Object?>)>[];
    var full = true;
    var prepareToken = 'd' * 64;
    var closing = false;
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        if (closing) return;
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        final type = message['type'] as String;
        final payload = (message['payload'] as Map? ?? {})
            .cast<String, Object?>();
        calls.add((type, payload));
        final response = switch (type) {
          'mobile.hello' => {
            'runtimeCapabilities': [
              mobileCommittedAiReviewPreparationCapability,
              if (full) mobileCommittedAiReviewCapability,
            ],
          },
          'mobile.workspaceGit.aiReviewPrepare' =>
            (receipt()..['reviewToken'] = prepareToken),
          'mobile.workspaceGit.aiReviewGenerate' => generated(),
          'mobile.workspaceGit.aiReviewProgress' => {
            'requestToken': generationToken,
            'active': true,
            'phase': 'generating',
            'completedChunks': 0,
            'totalChunks': 1,
          },
          'mobile.workspaceGit.aiReviewCancel' => {
            'requestToken': generationToken,
            'canceled': true,
          },
          _ => <String, Object?>{},
        };
        if (message['id'] != null && socket.readyState == WebSocket.open) {
          socket.add(
            jsonEncode({'id': message['id'], 'ok': true, 'payload': response}),
          );
        }
      });
    });
    addTearDown(() async {
      closing = true;
      for (final client in clients) {
        await client.dispose();
      }
      for (final socket in sockets) {
        await socket.close();
      }
      await server.close(force: true);
    });
    Future<MobileRuntimeClient> connect() async {
      final client = await MobileRuntimeClient.connect(
        'ws://${server.address.address}:${server.port}',
      );
      clients.add(client);
      await client.authenticate(deviceId: 'phone', deviceToken: 'token');
      return client;
    }

    final client = await connect();
    expect(client.supportsCommittedAiReview, isTrue);
    final preparation = await client.prepareCommittedAiReview(selection);
    await expectLater(
      client.generateCommittedAiReview(
        preparation,
        requestToken: generationToken,
        confirmed: false,
      ),
      throwsFormatException,
    );
    expect(
      calls.where((call) => call.$1 == 'mobile.workspaceGit.aiReviewGenerate'),
      isEmpty,
    );
    final result = await client.generateCommittedAiReview(
      preparation,
      requestToken: generationToken,
      confirmed: true,
    ) as MobileCodeReviewResult;
    expect(result.findings.single.title, 'Unexpected return');
    final cache = MobileCommittedReviewCache.forClient(client);
    expect(cache.recall(preparation, 'en'), isNull);
    cache.remember(preparation, 'en', result);
    final reopened = await client.prepareCommittedAiReview(selection);
    expect(cache.recall(reopened, 'en'), same(result));
    prepareToken = 'e' * 64;
    final revisedSettings = await client.prepareCommittedAiReview(selection);
    expect(cache.recall(revisedSettings, 'en'), isNull);
    expect(
      calls.where((call) => call.$1 == 'mobile.workspaceGit.aiReviewPrepare'),
      hasLength(3),
    );
    expect(
      calls
          .singleWhere(
            (call) => call.$1 == 'mobile.workspaceGit.aiReviewGenerate',
          )
          .$2,
      {
        'selection': selection.toPayload(),
        'reviewToken': preparation.reviewToken,
        'requestToken': generationToken,
        'confirmed': true,
      },
    );
    expect(
      (await client.committedAiReviewProgress(generationToken)).active,
      isTrue,
    );
    expect(await client.cancelCommittedAiReview(generationToken), isTrue);
    full = false;
    final legacy = await connect();
    expect(legacy.supportsCommittedAiReviewPreparation, isTrue);
    expect(legacy.supportsCommittedAiReview, isFalse);
    await expectLater(
      legacy.generateCommittedAiReview(
        preparation,
        requestToken: generationToken,
        confirmed: true,
      ),
      throwsUnsupportedError,
    );
    expect(
      calls.where((call) => call.$1 == 'mobile.workspaceGit.aiReviewGenerate'),
      hasLength(1),
    );
  });
}
