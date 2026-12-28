import 'package:alera_web/src/features/workbench/domain/file_diff.dart';
import 'package:alera_web/src/features/workbench/presentation/diff_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

void main() {
  testWidgets('a click on the number of a changed line offers to stage it', (
    tester,
  ) async {
    final chosen = <DiffLine>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: DiffView(
            files: const [
              (
                path: 'a.txt',
                patch: '@@ -1,2 +1,3 @@\n one\n-two\n+TWO\n+three\n',
                truncated: false,
              ),
            ],
            onLine: (line, _) => chosen.add(line),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    // The first line of a change can be recognized.
    final marks = find.byIcon(LucideIcons.squareCheck);
    expect(marks, findsWidgets);
    await tester.tap(marks.last, kind: .mouse);
    await tester.pumpAndSettle();
    await tester.tap(find.text('1').first, kind: .mouse);
    await tester.pumpAndSettle();
    expect(
      [for (final line in chosen) (line.kind, line.oldNumber)],
      [(DiffLineKind.removed, 2)],
    );
  }, variant: TargetPlatformVariant.only(.windows));
}
