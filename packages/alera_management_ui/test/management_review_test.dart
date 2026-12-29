import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_flow_test.dart' hide main;

const _target = ManagementReviewTarget(
  workspaceId: 'main',
  workspaceName: 'fix-login',
  assignmentId: 'work',
);

ManagementJson _answer({
  String state = 'ready',
  bool base = true,
  String mergeBase = 'aaa',
  bool onBase = false,
  ManagementJson? work,
}) => {
  'state': state,
  'projectId': 'app',
  'projectName': 'App',
  'workspaceId': 'main',
  'workspaceInstanceId': 'one',
  'workspaceName': 'fix-login',
  'branch': 'fix/login',
  'head': 'bbb',
  'onBase': onBase,
  'base': base ? {'name': 'develop', 'mergeBase': mergeBase} : null,
  'work': work,
};

class _Page {
  _Page(ManagementJson answer) {
    host.answers['roomReview'] = (request) {
      asked.add(request);
      if (refuse) throw StateError('gone');
      return this.answer;
    };
    this.answer = answer;
  }
  final host = Host();
  final asked = <ManagementJson>[];
  final opened = <String>[];
  late ManagementJson answer;
  bool refuse = false;
  bool opens = true;

  Widget _named(String name, ManagementReview review, int refreshed) =>
      Text('$name ${review.mergeBase}..${review.head} #$refreshed');

  Widget widget({
    ManagementReviewView view = ManagementReviewView.changes,
    double width = 900,
    String? hostName,
  }) => MaterialApp(
    home: Center(
      child: SizedBox(
        width: width,
        child: ManagementReviewPage(
          client: host.client,
          target: _target,
          view: view,
          hostName: hostName,
          branchChanges: (_, review, n) => _named('branch', review, n),
          uncommitted: (_, review, n) => _named('open', review, n),
          graph: (_, review, n) => _named('graph', review, n),
          openWorktree: (review) async {
            opened.add(review.workspaceId);
            return opens;
          },
        ),
      ),
    ),
  );
}

void main() {
  testWidgets('it says where it is and changes what is compared', (
    tester,
  ) async {
    final page = _Page(
      _answer(
        work: {
          'files': [
            {
              'path': 'lib/a.dart',
              'added': 1,
              'removed': 1,
              'diff': '--- a/x\n+++ b/x\n@@ -1 +1 @@\n-old\n+new\n',
            },
          ],
          'more': 0,
          'shared': false,
        },
      ),
    );
    for (final width in [340.0, 900.0]) {
      await tester.pumpWidget(page.widget(width: width));
      await tester.pumpAndSettle();
      expect(find.text('App › fix-login › fix/login'), findsOneWidget);
      expect(tester.takeException(), isNull);
    }
    expect(page.asked.first, {'workspaceId': 'main', 'assignmentId': 'work'});
    expect(find.text('branch aaa..bbb #1'), findsOneWidget);
    expect(find.text('vs develop'), findsOneWidget);
    await tester.tap(find.text('Uncommitted'));
    await tester.pumpAndSettle();
    expect(find.text('open aaa..bbb #1'), findsOneWidget);
    await tester.tap(find.byKey(const Key('management-review-refresh')));
    await tester.pumpAndSettle();
    expect(find.text('open aaa..bbb #2'), findsOneWidget);
    await tester.tap(find.text('This Work'));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('a.dart'));
    await tester.pumpAndSettle();
    expect(find.textContaining('+new'), findsOneWidget);
    // It came with the answer.
    expect(
      page.host.requests.where((request) => request.$1 == 'roomChangeDiff'),
      isEmpty,
    );
  });

  testWidgets('a reported work reads its differences from the report', (
    tester,
  ) async {
    final page = _Page(
      _answer(
        work: {
          'messageId': 'message-4',
          'files': [
            {'path': 'lib/a.dart', 'added': 1, 'removed': 0},
          ],
          'more': 0,
          'shared': false,
        },
      ),
    );
    page.host.answers['roomChangeDiff'] = (request) {
      expect(request, {'messageId': 'message-4', 'path': 'lib/a.dart'});
      return {'diff': '@@ -0,0 +1 @@\n+fresh\n', 'truncated': false};
    };
    await tester.pumpWidget(page.widget());
    await tester.pumpAndSettle();
    await tester.tap(find.text('This Work'));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('a.dart'));
    await tester.pumpAndSettle();
    expect(find.textContaining('+fresh'), findsOneWidget);
  });

  testWidgets('it says why there is nothing to compare', (tester) async {
    for (final (answer, words) in [
      (_answer(state: 'gone'), 'This worktree was removed'),
      (_answer(state: 'noGit'), 'This folder is not in Git'),
      (_answer(state: 'failed'), 'could not be read'),
      (_answer(onBase: true), 'on the base branch fix/login itself'),
      (_answer(base: false), 'No base branch'),
      (_answer(mergeBase: 'bbb'), 'no commits that develop does not have'),
      ({..._answer(), 'head': null}, 'no commits yet'),
    ]) {
      final page = _Page(answer);
      await tester.pumpWidget(page.widget());
      await tester.pumpAndSettle();
      expect(find.textContaining(words), findsOneWidget, reason: words);
      // Only a worktree that is there can be opened.
      expect(
        find.text('Open in This Worktree'),
        answer['state'] == 'ready' ? findsOneWidget : findsNothing,
      );
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('it goes to the worktree only when asked', (tester) async {
    final page = _Page(_answer())..opens = false;
    await tester.pumpWidget(
      page.widget(view: ManagementReviewView.graph, hostName: 'Studio'),
    );
    await tester.pumpAndSettle();
    expect(find.text('graph aaa..bbb #1'), findsOneWidget);
    expect(find.text('Uncommitted'), findsNothing);
    expect(find.text('Studio › App › fix-login › fix/login'), findsOneWidget);
    expect(page.opened, isEmpty);
    await tester.tap(find.text('Open in This Worktree'));
    await tester.pumpAndSettle();
    expect(page.opened, ['main']);
    expect(find.text('This worktree could not be opened.'), findsOneWidget);
  });

  testWidgets('a failed refresh keeps what is there', (tester) async {
    final page = _Page(_answer());
    await tester.pumpWidget(page.widget());
    await tester.pumpAndSettle();
    page.refuse = true;
    await tester.tap(find.byKey(const Key('management-review-refresh')));
    await tester.pumpAndSettle();
    expect(find.text('branch aaa..bbb #1'), findsOneWidget);
    expect(find.text('The worktree could not be read.'), findsOneWidget);
  });
}
