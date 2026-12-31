import 'package:alera_management_ui/alera_shared_surfaces.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'dialog surface applies supplied constraints and shape',
    (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: AleraDialogSurface(
            backgroundColor: Colors.black,
            insetPadding: EdgeInsets.all(18),
            borderRadius: 12,
            borderColor: Colors.red,
            maxWidth: 240,
            maxHeight: 120,
            child: Text('Dialog content'),
          ),
        ),
      );

      final dialog = tester.widget<Dialog>(find.byType(Dialog));
      expect(dialog.backgroundColor, Colors.black);
      expect(dialog.insetPadding, const EdgeInsets.all(18));
      final shape = dialog.shape! as RoundedRectangleBorder;
      expect(shape.borderRadius, BorderRadius.circular(12));
      expect(shape.side.color, Colors.red);
      final hasDialogConstraints = tester
          .widgetList<ConstrainedBox>(find.byType(ConstrainedBox))
          .any(
            (constraints) =>
                constraints.constraints.maxWidth == 240 &&
                constraints.constraints.maxHeight == 120,
          );
      expect(hasDialogConstraints, isTrue);
    },
  );

  testWidgets(
    'badge surface keeps its single-line label and supplied style',
    (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: AleraBadgeSurface(
            label: 'Primary workspace',
            padding: EdgeInsets.symmetric(horizontal: 6, vertical: 2),
            backgroundColor: Colors.blue,
            foregroundColor: Colors.white,
            borderRadius: 20,
          ),
        ),
      );

      final text = tester.widget<Text>(find.text('Primary workspace'));
      expect(text.maxLines, 1);
      expect(text.overflow, TextOverflow.ellipsis);
      final container = tester.widget<Container>(
        find.descendant(
          of: find.byType(AleraBadgeSurface),
          matching: find.byType(Container),
        ),
      );
      final decoration = container.decoration! as BoxDecoration;
      expect(decoration.color, Colors.blue);
      expect(decoration.borderRadius, BorderRadius.circular(20));
    },
  );

  testWidgets(
    'status dot surface uses the active color and override',
    (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: AleraStatusDotSurface(
            active: true,
            activeColor: Colors.green,
            inactiveColor: Colors.grey,
            size: 10,
          ),
        ),
      );

      final dot = tester.widget<Container>(
        find.descendant(
          of: find.byType(AleraStatusDotSurface),
          matching: find.byType(Container),
        ),
      );
      expect((dot.decoration! as BoxDecoration).color, Colors.green);
      expect(dot.width, 10);
      expect(dot.height, 10);

      await tester.pumpWidget(
        const MaterialApp(
          home: AleraStatusDotSurface(
            active: false,
            activeColor: Colors.green,
            inactiveColor: Colors.grey,
            size: 10,
          ),
        ),
      );
      final inactive = tester.widget<Container>(
        find.descendant(
          of: find.byType(AleraStatusDotSurface),
          matching: find.byType(Container),
        ),
      );
      expect((inactive.decoration! as BoxDecoration).color, Colors.grey);

      await tester.pumpWidget(
        const MaterialApp(
          home: AleraStatusDotSurface(
            active: false,
            activeColor: Colors.green,
            inactiveColor: Colors.grey,
            size: 10,
            color: Colors.red,
          ),
        ),
      );
      final override = tester.widget<Container>(
        find.descendant(
          of: find.byType(AleraStatusDotSurface),
          matching: find.byType(Container),
        ),
      );
      expect((override.decoration! as BoxDecoration).color, Colors.red);
    },
  );

  testWidgets(
    'empty state surface lays out localized copy and action',
    (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: AleraEmptyStateSurface(
            title: 'No results',
            message: 'Try another search.',
            icon: Icons.search,
            action: Text('Clear'),
            maxWidth: 320,
            padding: EdgeInsets.all(24),
            iconSize: 28,
            iconColor: Colors.grey,
            iconSpacing: 12,
            titleSpacing: 8,
            actionSpacing: 16,
            messageColor: Colors.white70,
          ),
        ),
      );

      expect(find.text('No results'), findsOneWidget);
      expect(find.text('Try another search.'), findsOneWidget);
      expect(find.text('Clear'), findsOneWidget);
      expect(find.byIcon(Icons.search), findsOneWidget);
    },
  );

  testWidgets(
    'history edit status only offers retry in recoverable phases',
    (tester) async {
      var retryCount = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: AleraHistoryEditStatusSurface(
            phase: 'rolledBack',
            message: 'The corrected history is ready.',
            retryLabel: 'Retry Correction',
            error: 'The corrected message was not accepted.',
            onRetry: () => retryCount++,
            padding: const EdgeInsets.all(8),
            errorColor: Colors.red,
          ),
        ),
      );

      expect(find.text('The corrected history is ready.'), findsOneWidget);
      expect(
        find.text('The corrected message was not accepted.'),
        findsOneWidget,
      );
      await tester.tap(find.text('Retry Correction'));
      expect(retryCount, 1);

      await tester.pumpWidget(
        MaterialApp(
          home: AleraHistoryEditStatusSurface(
            phase: 'resending',
            message: 'Sending the corrected message.',
            retryLabel: 'Retry Correction',
            onRetry: () {},
            padding: const EdgeInsets.all(8),
            errorColor: Colors.red,
          ),
        ),
      );
      expect(find.text('Retry Correction'), findsNothing);

      await tester.pumpWidget(
        const MaterialApp(
          home: AleraHistoryEditStatusSurface(
            phase: 'completed',
            message: 'Completed.',
            retryLabel: 'Retry Correction',
            padding: EdgeInsets.all(8),
            errorColor: Colors.red,
          ),
        ),
      );
      expect(find.text('Completed.'), findsNothing);
    },
  );

  testWidgets(
    'section header surface uppercases the label and keeps actions',
    (tester) async {
      await tester.pumpWidget(
        const MaterialApp(
          home: AleraSectionHeaderSurface(
            label: 'Recent projects',
            leadingIcon: Icons.folder,
            trailing: Icon(Icons.more_horiz),
            padding: EdgeInsets.all(8),
            iconSize: 12,
            iconGap: 6,
            foregroundColor: Colors.grey,
            letterSpacing: 0.6,
            fontWeight: FontWeight.w600,
          ),
        ),
      );

      expect(find.text('RECENT PROJECTS'), findsOneWidget);
      expect(find.byIcon(Icons.folder), findsOneWidget);
      expect(find.byIcon(Icons.more_horiz), findsOneWidget);
    },
  );
}
