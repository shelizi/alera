import 'dart:async';

import 'package:flutter_localizations/flutter_localizations.dart';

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
    return MobileCommittedAiReviewPreparation.parse(
      metadata(selection),
      selection,
    );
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
          'preparation': metadata(preparation.selection),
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
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: MobileGitAiReviewPanel(
          client: client,
          selection: selection(kind),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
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
