import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/workbench/presentation/remove_workspace_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

void main() {
  late List<bool?> answers;

  Future<void> ask(WidgetTester tester, {required bool canDelete}) async {
    answers = [];
    await tester.pumpWidget(
      MaterialApp(
        theme: buildAleraWebTheme(),
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => answers.add(
              await askWorkspaceRemoval(
                context,
                workspace: workspace('child'),
                canDeleteBranch: canDelete,
                hasChildren: false,
              ),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
  }

  Future<void> press(WidgetTester tester, String label) async {
    await tester.tap(find.text(label));
    await tester.pumpAndSettle();
  }

  testWidgets('the branch stays unless it is chosen', (tester) async {
    await ask(tester, canDelete: true);
    expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isFalse);
    expect(find.textContaining('is kept.'), findsOneWidget);
    await press(tester, 'Remove');
    expect(answers, [false]);

    await press(tester, 'Open');
    await press(tester, 'Also Delete the Local Branch');
    expect(find.textContaining('is kept.'), findsNothing);
    await press(tester, 'Remove');
    expect(answers, [false, true]);

    // It is asked anew each time.
    await press(tester, 'Open');
    expect(tester.widget<Checkbox>(find.byType(Checkbox)).value, isFalse);
    await press(tester, 'Cancel');
    expect(answers, [false, true, null]);
  });

  testWidgets('a Host that cannot delete it safely gets no choice', (
    tester,
  ) async {
    await ask(tester, canDelete: false);
    expect(find.byType(Checkbox), findsNothing);
    await press(tester, 'Remove');
    expect(answers, [false]);
  });

  testWidgets('a branch that is not merged is asked about again', (
    tester,
  ) async {
    final confirmed = <bool>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async => confirmed.add(
              await confirmUnmergedBranch(
                context,
                .new(
                  branch: 'topic',
                  tip: 'a' * 40,
                  commits: confirmed.isEmpty ? 3 : null,
                ),
              ),
            ),
            child: const Text('Open'),
          ),
        ),
      ),
    );
    await press(tester, 'Open');
    expect(find.textContaining('nor pushed: 3.'), findsOneWidget);
    await press(tester, 'Cancel');
    await press(tester, 'Open');
    expect(find.textContaining('It is not known'), findsOneWidget);
    await press(tester, 'Remove with Branch');
    expect(confirmed, [false, true]);
  });
}
