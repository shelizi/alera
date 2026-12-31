import 'dart:ui' as ui;

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'indeterminate spinner keeps Material size, theme styling, and loading semantics',
    (tester) async {
      final semantics = tester.ensureSemantics();
      await tester.pumpWidget(
        MaterialApp(
          theme: ThemeData(
            progressIndicatorTheme: const ProgressIndicatorThemeData(
              color: Colors.orange,
              strokeWidth: 2.5,
            ),
          ),
          home: const Scaffold(
            body: Center(
              child: ManagementSpinner.indeterminate(
                semanticsLabel: 'Loading review',
              ),
            ),
          ),
        ),
      );

      final spinner = tester.widget<ManagementSpinner>(
        find.byType(ManagementSpinner),
      );
      expect(spinner.size, 36);
      expect(
        find.descendant(
          of: find.byType(ManagementSpinner),
          matching: find.byWidgetPredicate(
            (widget) =>
                widget is SizedBox && widget.width == 36 && widget.height == 36,
          ),
        ),
        findsOneWidget,
      );
      final indicator = tester.widget<CircularProgressIndicator>(
        find.byType(CircularProgressIndicator),
      );
      expect(indicator.color, Colors.orange);
      expect(indicator.strokeWidth, 2.5);
      expect(
        tester.getSemantics(find.byType(ManagementSpinner)),
        isSemantics(
          label: 'Loading review',
          value: '',
          role: ui.SemanticsRole.loadingSpinner,
        ),
      );
      await tester.pumpWidget(const SizedBox());
      // A handle has to go before the test ends, a tear down is too late.
      semantics.dispose();
    },
  );

  testWidgets('indeterminate spinner pauses when animations are disabled', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: MediaQuery(
          data: const MediaQueryData(disableAnimations: true),
          child: const Scaffold(
            body: Center(child: ManagementSpinner.indeterminate()),
          ),
        ),
      ),
    );

    // The first frame hands the focus to the route, which asks for one more.
    await tester.pump();
    expect(tester.binding.hasScheduledFrame, isFalse);
    var frames = 0;
    for (var i = 0; i < 100; i++) {
      await tester.pump(const Duration(milliseconds: 10));
      if (tester.binding.hasScheduledFrame) frames++;
    }
    expect(frames, 0);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('indeterminate spinner honors compact color and size overrides', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: Center(
            child: ManagementSpinner.indeterminate(
              size: 12,
              color: Colors.teal,
              strokeWidth: 1.5,
            ),
          ),
        ),
      ),
    );

    final spinner = tester.widget<ManagementSpinner>(
      find.byType(ManagementSpinner),
    );
    expect(spinner.size, 12);
    expect(
      find.descendant(
        of: find.byType(ManagementSpinner),
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is SizedBox && widget.width == 12 && widget.height == 12,
        ),
      ),
      findsOneWidget,
    );
    final indicator = tester.widget<CircularProgressIndicator>(
      find.byType(CircularProgressIndicator),
    );
    expect(indicator.color, Colors.teal);
    expect(indicator.strokeWidth, 1.5);
    await tester.pumpWidget(const SizedBox());
  });
}
