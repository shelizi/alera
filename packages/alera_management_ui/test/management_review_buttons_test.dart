import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

void main() {
  const changes = Key('management-review-changes');
  const graph = Key('management-review-graph');

  for (final phone in [false, true]) {
    testWidgets('work cards lead to its worktree, phone: $phone', (
      tester,
    ) async {
      final rooms = Rooms()
        ..unread = 0
        ..extra = {
          'features': ['review'],
        }
        ..report('First try')
        ..report('Build fixed')
        ..say(
          'App › docs',
          more: {
            'author': 'bot',
            'authorId': bot,
            'authorName': 'Scout',
            'showsWorktree': {
              'projectId': 'app',
              'workspaceId': 'docs',
              'workspaceInstanceId': 'two',
              'workspaceName': 'docs',
            },
          },
        );
      final opened = <(ManagementReviewTarget, ManagementReviewView)>[];
      await tester.pumpWidget(
        rooms.panel(
          phone: phone,
          openReview: (target, view) => opened.add((target, view)),
        ),
      );
      await settle(tester);
      await tester.tap(find.byKey(entrance));
      await settle(tester);
      // The newest card of the work, and what the Bot shows, which is lower.
      expect(find.byKey(changes), findsNWidgets(2));
      await tester.tap(find.byKey(changes).last);
      await tester.tap(find.byKey(graph).first);
      final [(work, seen), (shown, drawn)] = opened;
      expect(seen, ManagementReviewView.changes);
      expect(work.workspaceId, 'main');
      expect(work.assignmentId, worker);
      expect(work.messageId, isNull);
      expect(drawn, ManagementReviewView.graph);
      expect(shown.workspaceInstanceId, 'two');
      expect(shown.assignmentId, isNull);
      await close(tester);
    });
  }

  testWidgets('a Host or an app without it shows no buttons', (tester) async {
    for (final (features, offered) in [
      (<String>[], true),
      (['review'], false),
    ]) {
      final rooms = Rooms()
        ..unread = 0
        ..extra = {'features': features}
        ..report('Build fixed');
      await tester.pumpWidget(
        rooms.panel(openReview: offered ? (_, _) {} : null),
      );
      await settle(tester);
      await tester.tap(find.byKey(entrance));
      await settle(tester);
      expect(find.byKey(changes), findsNothing);
      await close(tester);
    }
  });
}
