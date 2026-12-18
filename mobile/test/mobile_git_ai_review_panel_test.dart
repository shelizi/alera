import 'dart:async';

import 'package:flutter_localizations/flutter_localizations.dart';

import 'package:alera_mobile/src/features/runtime/application/mobile_committed_review_cache.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_ai_review_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

MobileCommittedAiReviewSelection selection([
  MobileCommittedAiReviewKind kind = MobileCommittedAiReviewKind.codeReview,
]) => MobileCommittedAiReviewSelection(
  workspaceId: 'ws',
  baseCommit: 'a' * 40,
  targetCommit: 'b' * 40,
  relativePath: 'src/main.rs',
  kind: kind,
);

Map<String, Object?> metadata(MobileCommittedAiReviewSelection selection) => {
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

class _Client implements MobileCommittedAiReviewClient {
  int prepares = 0;
  int runs = 0;
  int polls = 0;
  int cancels = 0;
  bool supported = true;
  String? token;
  String configurationMarker = 'd';
  String instanceId = 'instance';
  Completer<void>? prepareGate;
  MobileCommittedAiReviewPreparation? prepared;
  Completer<MobileCommittedAiReviewResult>? pending;

  @override
  bool get supportsCommittedAiReviewPreparation => true;
  @override
  bool get supportsCommittedAiReview => supported;
  @override
  Future<MobileCommittedAiReviewPreparation> prepareCommittedAiReview(
    MobileCommittedAiReviewSelection selection,
  ) async {
    prepares++;
    await prepareGate?.future;
    return MobileCommittedAiReviewPreparation.parse({
      ...metadata(selection),
      'reviewToken': configurationMarker * 64,
      'instanceId': instanceId,
    }, selection);
  }

  @override
  Future<MobileCommittedAiReviewResult> generateCommittedAiReview(
    MobileCommittedAiReviewPreparation preparation, {
    required String requestToken,
    required bool confirmed,
  }) {
    expect(confirmed, isTrue);
    runs++;
    token = requestToken;
    prepared = preparation;
    pending = Completer<MobileCommittedAiReviewResult>();
    return pending!.future;
  }

  @override
  Future<MobileCommittedAiReviewProgress> committedAiReviewProgress(
    String requestToken,
  ) async {
    expect(requestToken, token);
    polls++;
    return MobileCommittedAiReviewProgress.parse({
      'requestToken': requestToken,
      'active': true,
      'phase': 'generating',
      'completedChunks': 0,
      'totalChunks': 1,
    }, requestToken);
  }

  @override
  Future<bool> cancelCommittedAiReview(String requestToken) async {
    expect(requestToken, token);
    cancels++;
    return true;
  }

  void complete() {
    final preparation = prepared!;
    final review =
        preparation.selection.kind == MobileCommittedAiReviewKind.codeReview;
    final result = review
        ? {
            'summaries': ['Updated return'],
            'findings': [
              {
                'severity': 'high',
                'anchor': {
                  'row': 6,
                  'path': 'src/main.rs',
                  'line': 1,
                  'side': 'after',
                  'evidence': 'return 1;',
                },
                'title': 'Wrong return',
                'explanation': 'Caller expects zero',
                'suggestion': 'Return zero',
              },
              {
                'severity': 'low',
                'anchor': {
                  'row': 7,
                  'path': 'src/main.rs',
                  'line': 2,
                  'side': 'after',
                  'evidence': 'return 2;',
                },
                'title': 'Small defect',
                'explanation': 'Another issue',
                'suggestion': 'Correct it',
              },
            ],
            'skippedChunks': 0,
          }
        : {
            'summary': 'Updated return',
            'readingDiff': '-old\n+new\n',
            'changedLines': 2,
            'retainedChangedLines': 2,
          };
    pending!.complete(
      MobileCommittedAiReviewResult.parse(
        {
          'requestToken': token,
          'preparation': {
            ...metadata(preparation.selection),
            'reviewToken': preparation.reviewToken,
            'instanceId': preparation.instanceId,
          },
          'result': result,
        },
        preparation,
        token!,
      ),
    );
  }
}

Future<void> mount(
  WidgetTester tester,
  MobileCommittedAiReviewClient client, {
  MobileCommittedAiReviewKind kind = MobileCommittedAiReviewKind.codeReview,
  MobileCommittedAiReviewSelection? selected,
  Locale locale = const Locale('en'),
}) async {
  await tester.pumpWidget(
    MaterialApp(
      locale: locale,
      supportedLocales: const [Locale('en'), Locale('ja')],
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      home: Scaffold(
        body: MobileGitAiReviewPanel(
          client: client,
          selection: selected ?? selection(kind),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('reopening waits for fresh Host preparation then reuses result', (
    tester,
  ) async {
    final client = _Client();
    await mount(tester, client);
    await tester.tap(find.text('Run review'));
    await tester.pump();
    client.complete();
    await tester.pumpAndSettle();
    expect(find.text('2 findings'), findsOneWidget);

    await tester.pumpWidget(const MaterialApp(home: SizedBox()));
    client.prepareGate = Completer<void>();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MobileGitAiReviewPanel(client: client, selection: selection()),
        ),
      ),
    );
    expect(find.text('2 findings'), findsNothing);
    expect(find.text('Preparing Git diff…'), findsOneWidget);
    client.prepareGate!.complete();
    await tester.pumpAndSettle();
    expect(client.prepares, 2);
    expect(client.runs, 1);
    expect(find.text('2 findings'), findsOneWidget);

    await tester.tap(find.text('Prepare again'));
    await tester.pumpAndSettle();
    expect(client.prepares, 3);
    expect(client.runs, 1);
    expect(find.text('2 findings'), findsNothing);
    expect(find.text('Run review'), findsOneWidget);
    await tester.tap(find.text('Run review'));
    await tester.pump();
    await tester.tap(find.text('Cancel review'));
    await tester.pumpAndSettle();
    client.complete();
    await tester.pumpAndSettle();
    await tester.pumpWidget(const MaterialApp(home: SizedBox()));
    await mount(tester, client);
    expect(find.text('2 findings'), findsOneWidget);
    expect(client.runs, 2);

    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    expect(find.text('2 findings'), findsNothing);
    await tester.pumpWidget(const MaterialApp(home: SizedBox()));
    await mount(tester, client);
    expect(find.text('Run review'), findsOneWidget);
    expect(client.runs, 2);
  });

  testWidgets('cache misses on changed mode, settings, scope or language', (
    tester,
  ) async {
    final client = _Client();
    await mount(tester, client);
    await tester.tap(find.text('Run review'));
    await tester.pump();
    client.complete();
    await tester.pumpAndSettle();
    expect(find.text('2 findings'), findsOneWidget);

    await mount(tester, client, locale: const Locale('ja'));
    expect(find.text('レビューを実行'), findsOneWidget);
    expect(find.textContaining('Wrong return'), findsNothing);
    await mount(tester, client, kind: MobileCommittedAiReviewKind.readingDiff);
    expect(find.text('Run review'), findsOneWidget);
    expect(find.text('2 findings'), findsNothing);
    await mount(
      tester,
      client,
      selected: MobileCommittedAiReviewSelection(
        workspaceId: 'ws',
        baseCommit: 'a' * 40,
        targetCommit: 'e' * 40,
        kind: MobileCommittedAiReviewKind.codeReview,
      ),
    );
    expect(find.text('Run review'), findsOneWidget);
    client.configurationMarker = 'e';
    await mount(tester, client);
    expect(find.text('Run review'), findsOneWidget);
    expect(find.text('2 findings'), findsNothing);
    final replacement = _Client();
    await mount(tester, replacement);
    expect(find.text('Run review'), findsOneWidget);
    expect(replacement.runs, 0);
    expect(client.runs, 1);
  });

  test(
    'cache is bounded, expires, and clears across Host/workspace scope',
    () async {
      final client = _Client();
      var now = DateTime.utc(2026, 12, 19);
      final cache = MobileCommittedReviewCache(now: () => now);
      Future<MobileCommittedAiReviewResult> save(int number) async {
        final selected = MobileCommittedAiReviewSelection(
          workspaceId: 'ws',
          baseCommit: 'a' * 40,
          targetCommit: number.toRadixString(16).padLeft(40, '0'),
          relativePath: 'src/main.rs',
          kind: MobileCommittedAiReviewKind.codeReview,
        );
        final prepared = await client.prepareCommittedAiReview(selected);
        expect(cache.recall(prepared, 'en'), isNull);
        final pending = client.generateCommittedAiReview(
          prepared,
          requestToken: newMobileCommittedAiReviewToken(),
          confirmed: true,
        );
        client.complete();
        final result = await pending;
        cache.remember(prepared, 'en', result);
        return result;
      }

      final first = await save(1);
      for (var index = 2; index <= 8; index++) {
        await save(index);
      }
      expect(cache.recall(first.preparation, 'en'), same(first));
      final newest = await save(9);
      expect(cache.recall(first.preparation, 'en'), same(first));
      final evicted = await client.prepareCommittedAiReview(
        MobileCommittedAiReviewSelection(
          workspaceId: 'ws',
          baseCommit: 'a' * 40,
          targetCommit: '2'.padLeft(40, '0'),
          relativePath: 'src/main.rs',
          kind: MobileCommittedAiReviewKind.codeReview,
        ),
      );
      expect(cache.recall(evicted, 'en'), isNull);
      now = now.add(const Duration(minutes: 30));
      expect(cache.recall(newest.preparation, 'en'), isNull);
      final scoped = await save(10);
      client.instanceId = 'restarted';
      expect(
        cache.recall(
          await client.prepareCommittedAiReview(scoped.preparation.selection),
          'en',
        ),
        isNull,
      );
      cache.remember(scoped.preparation, 'en', scoped);
      expect(cache.recall(scoped.preparation, 'en'), isNull);
    },
  );

  testWidgets('language changes preserve prepared review without running it', (
    tester,
  ) async {
    final client = _Client();
    final language = ValueNotifier<Locale>(const Locale('en'));
    addTearDown(language.dispose);
    final selected = selection();
    await tester.pumpWidget(
      ValueListenableBuilder<Locale>(
        valueListenable: language,
        builder: (_, value, _) => MaterialApp(
          locale: value,
          supportedLocales: const [Locale('en'), Locale('ja')],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: Scaffold(
            body: MobileGitAiReviewPanel(client: client, selection: selected),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Run review'), findsOneWidget);
    language.value = const Locale('ja');
    await tester.pumpAndSettle();
    expect(find.text('レビューを実行'), findsOneWidget);
    expect(find.textContaining('claude · sonnet'), findsOneWidget);
    expect(client.prepares, 1);
    expect(client.runs, 0);
  });

  testWidgets(
    'prepares only; explicit run shows progress and severity-filtered findings',
    (tester) async {
      final client = _Client();
      await mount(tester, client);
      expect(client.prepares, 1);
      expect(client.runs, 0);
      expect(find.textContaining('claude · sonnet'), findsOneWidget);
      await tester.tap(find.text('Run review'));
      await tester.pump();
      expect(client.runs, 1);
      await tester.pump(const Duration(seconds: 1));
      expect(client.polls, 1);
      expect(find.text('Reviewed 0 / 1 chunks'), findsOneWidget);
      client.complete();
      await tester.pumpAndSettle();
      expect(find.text('2 findings'), findsOneWidget);
      await tester.tap(find.text('high (1)'));
      await tester.pumpAndSettle();
      expect(find.text('HIGH · Wrong return'), findsOneWidget);
      expect(find.text('LOW · Small defect'), findsNothing);
      expect(find.text('src/main.rs:1 (after)'), findsOneWidget);
      expect(find.text('Prepare again'), findsOneWidget);
    },
  );

  testWidgets('cancel retires request and discards late successful result', (
    tester,
  ) async {
    final client = _Client();
    await mount(tester, client);
    await tester.tap(find.text('Run review'));
    await tester.pump();
    await tester.tap(find.text('Cancel review'));
    await tester.pumpAndSettle();
    expect(client.cancels, 1);
    client.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('Review canceled locally'), findsOneWidget);
    expect(find.text('2 findings'), findsNothing);
    expect(find.text('Retry preparation'), findsOneWidget);
  });

  testWidgets(
    'replacing the connection cancels old work and requires new confirmation',
    (tester) async {
      final original = _Client();
      await mount(tester, original);
      await tester.tap(find.text('Run review'));
      await tester.pump();
      final replacement = _Client();
      await mount(tester, replacement);
      expect(original.cancels, 1);
      expect(replacement.prepares, 1);
      expect(replacement.runs, 0);
      original.complete();
      await tester.pumpAndSettle();
      expect(find.text('2 findings'), findsNothing);
      expect(find.text('Run review'), findsOneWidget);
    },
  );

  testWidgets('Reading Diff is lazy display-only, not an applicable patch', (
    tester,
  ) async {
    final client = _Client();
    await mount(tester, client, kind: MobileCommittedAiReviewKind.readingDiff);
    await tester.tap(find.text('Run review'));
    await tester.pump();
    client.complete();
    await tester.pumpAndSettle();
    expect(find.text('Reading Diff · non-applicable'), findsOneWidget);
    expect(find.text('Retained 2 / 2 changed lines'), findsOneWidget);
    expect(find.text('+new'), findsOneWidget);
    expect(find.textContaining('Apply patch'), findsNothing);
    await tester.pumpWidget(const MaterialApp(home: SizedBox()));
    await mount(tester, client, kind: MobileCommittedAiReviewKind.readingDiff);
    expect(find.text('+new'), findsOneWidget);
    expect(client.prepares, 2);
    expect(client.runs, 1);
  });

  testWidgets('disposing a running review requests cancellation', (
    tester,
  ) async {
    final client = _Client();
    await mount(tester, client);
    await tester.tap(find.text('Run review'));
    await tester.pump();
    await tester.pumpWidget(const MaterialApp(home: SizedBox()));
    await tester.pump();
    expect(client.cancels, 1);
    client.complete();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
}
