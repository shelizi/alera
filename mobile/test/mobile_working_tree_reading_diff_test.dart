import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_ai_review_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const selection = MobileCommittedAiReviewSelection.workingTree(
  workspaceId: 'ws',
  area: MobileReadingDiffArea.all,
  relativePath: 'src/main.rs',
);
const token = '01234567-89ab-4def-8123-456789abcdef';

Map<String, Object?> metadata() => {
  ...selection.toPayload(),
  'instanceId': 'instance',
  'selectedTag': null,
  'diffSha256': 'a' * 64,
  'reviewToken': 'b' * 64,
  'rawBytes': 300,
  'fileCount': 3,
  'chunkCount': 3,
  'skippedChunks': 0,
  'agent': 'claude',
  'model': 'sonnet',
  'reasoning': null,
  'timeoutSeconds': 120,
  'areas': [
    for (final area in ['staged', 'unstaged', 'untracked'])
      {'area': area, 'fileCount': 1, 'rawBytes': 100, 'chunkCount': 1},
  ],
};

Map<String, Object?> generation(String requestToken) => {
  'requestToken': requestToken,
  'preparation': metadata(),
  'result': {
    'sections': [
      for (final area in ['staged', 'unstaged', 'untracked'])
        {
          'area': area,
          'summary': 'Summary $area',
          'readingDiff': '+$area\n',
          'changedLines': 1,
          'retainedChangedLines': 1,
        },
    ],
    'changedLines': 3,
    'retainedChangedLines': 3,
  },
};

class _FixtureClient implements MobileCommittedAiReviewClient {
  int prepares = 0, runs = 0, cancels = 0;
  String? requestToken;
  Completer<MobileCommittedAiReviewResult>? pending;
  @override
  bool get supportsCommittedAiReviewPreparation => true;
  @override
  bool get supportsCommittedAiReview => true;
  @override
  Future<MobileCommittedAiReviewPreparation> prepareCommittedAiReview(
    MobileCommittedAiReviewSelection input,
  ) async {
    prepares++;
    return MobileCommittedAiReviewPreparation.parse(metadata(), input);
  }

  @override
  Future<MobileCommittedAiReviewResult> generateCommittedAiReview(
    MobileCommittedAiReviewPreparation preparation, {
    required String requestToken,
    required bool confirmed,
  }) {
    expect(confirmed, isTrue);
    runs++;
    this.requestToken = requestToken;
    pending = Completer<MobileCommittedAiReviewResult>();
    return pending!.future;
  }

  @override
  Future<MobileCommittedAiReviewProgress> committedAiReviewProgress(
    String requestToken,
  ) async => MobileCommittedAiReviewProgress.parse({
    'requestToken': requestToken,
    'active': true,
    'phase': 'generating',
    'completedChunks': 1,
    'totalChunks': 3,
  }, requestToken);
  @override
  Future<bool> cancelCommittedAiReview(String requestToken) async {
    cancels++;
    return true;
  }
}

void main() {
  test('working-tree preparation and result bind all areas and counts', () {
    final preparation = MobileCommittedAiReviewPreparation.parse(
      metadata(),
      selection,
    );
    expect(selection.toPayload()['targetCommit'], isNull);
    expect(selection.toPayload()['workingTreeArea'], 'all');
    expect(preparation.areas.map((area) => area.area.name), [
      'staged',
      'unstaged',
      'untracked',
    ]);
    final result = MobileCommittedAiReviewResult.parse(
      generation(token),
      preparation,
      token,
    ) as MobileWorkingTreeReadingDiffResult;
    expect(result.sections.map((section) => section.summary), [
      'Summary staged',
      'Summary unstaged',
      'Summary untracked',
    ]);
    expect(result.changedLines, 3);
    final bad = metadata();
    (bad['areas'] as List).removeLast();
    expect(
      () => MobileCommittedAiReviewPreparation.parse(bad, selection),
      throwsFormatException,
    );
    final wrong = generation(token);
    ((wrong['result'] as Map)['sections'] as List).removeLast();
    expect(
      () => MobileCommittedAiReviewResult.parse(wrong, preparation, token),
      throwsFormatException,
    );
    final changed = generation(token);
    (((changed['preparation'] as Map)['areas'] as List).first
            as Map)['rawBytes'] =
        101;
    expect(
      () => MobileCommittedAiReviewResult.parse(changed, preparation, token),
      throwsFormatException,
    );
    final reordered = generation(token);
    final sections = (reordered['result'] as Map)['sections'] as List;
    final first = sections.first;
    sections[0] = sections[1];
    sections[1] = first;
    expect(
      () => MobileCommittedAiReviewResult.parse(reordered, preparation, token),
      throwsFormatException,
    );
  });

  test(
    'WebSocket does not send working-tree scope to a committed-only Host',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final clients = <MobileRuntimeClient>[];
      final calls = <String>[];
      var support = false;
      server.listen((request) async {
        final socket = await WebSocketTransformer.upgrade(request);
        sockets.add(socket);
        socket.listen((raw) {
          final message = jsonDecode(raw as String) as Map<String, Object?>;
          final type = message['type'] as String;
          calls.add(type);
          final response = switch (type) {
            'mobile.hello' => {
              'runtimeCapabilities': [
                mobileCommittedAiReviewPreparationCapability,
                mobileCommittedAiReviewCapability,
                if (support) mobileWorkingTreeReadingDiffCapability,
              ],
            },
            'mobile.workspaceGit.aiReviewPrepare' => metadata(),
            'mobile.workspaceGit.aiReviewGenerate' => generation(
              (message['payload'] as Map)['requestToken'] as String,
            ),
            _ => <String, Object?>{},
          };
          if (message['id'] != null && socket.readyState == WebSocket.open) {
            socket.add(
              jsonEncode({
                'id': message['id'],
                'ok': true,
                'payload': response,
              }),
            );
          }
        });
      });
      addTearDown(() async {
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

      final old = await connect();
      expect(old.supportsWorkingTreeReadingDiff, isFalse);
      await expectLater(
        old.prepareCommittedAiReview(selection),
        throwsUnsupportedError,
      );
      expect(
        calls.where((call) => call == 'mobile.workspaceGit.aiReviewPrepare'),
        isEmpty,
      );
      support = true;
      final client = await connect();
      expect(client.supportsWorkingTreeReadingDiff, isTrue);
      final preparation = await client.prepareCommittedAiReview(selection);
      final result = await client.generateCommittedAiReview(
        preparation,
        requestToken: token,
        confirmed: true,
      ) as MobileWorkingTreeReadingDiffResult;
      expect(result.sections.length, 3);
      expect(
        calls.where((call) => call == 'mobile.workspaceGit.aiReviewPrepare'),
        hasLength(1),
      );
      expect(
        calls.where((call) => call == 'mobile.workspaceGit.aiReviewGenerate'),
        hasLength(1),
      );
    },
  );

  testWidgets(
    'working-tree panel confirms sensitive scope and shows separate results',
    (tester) async {
      final client = _FixtureClient();
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: MobileGitAiReviewPanel(client: client, selection: selection),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(client.runs, 0);
      expect(
        find.textContaining('Unsaved editor buffers are excluded'),
        findsOneWidget,
      );
      expect(find.text('Staged: 1 files · 1 chunks'), findsOneWidget);
      await tester.tap(find.text('Run review'));
      await tester.pump();
      expect(client.runs, 1);
      final requestToken = client.requestToken!;
      client.pending!.complete(
        MobileCommittedAiReviewResult.parse(
          generation(requestToken),
          MobileCommittedAiReviewPreparation.parse(metadata(), selection),
          requestToken,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Retained 3 / 3 changed lines'), findsOneWidget);
      await tester.scrollUntilVisible(
        find.text('Summary staged'),
        150,
        scrollable: find.byType(Scrollable).first,
      );
      expect(find.text('+staged'), findsOneWidget);
      await tester.scrollUntilVisible(
        find.text('Summary untracked'),
        150,
        scrollable: find.byType(Scrollable).first,
      );
      expect(find.text('Untracked'), findsOneWidget);
      expect(find.textContaining('Apply patch'), findsNothing);
    },
  );
}
