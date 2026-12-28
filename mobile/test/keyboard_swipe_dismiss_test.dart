import 'package:alera_mobile/src/app/keyboard_swipe_dismiss.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  // The test view is 800 by 600, so the keyboard starts at 400.
  Future<FocusNode> mount(
    WidgetTester tester, {
    TargetPlatform platform = TargetPlatform.iOS,
  }) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(platform: platform),
        builder: (_, child) => AleraKeyboardSwipeDismiss(child: child!),
        home: Scaffold(
          body: Column(
            children: [
              Expanded(
                child: ListView(
                  children: [
                    for (var i = 0; i < 40; i++) ListTile(title: Text('$i')),
                  ],
                ),
              ),
              TextField(focusNode: focus),
            ],
          ),
        ),
      ),
    );
    await tester.enterText(find.byType(TextField), 'draft');
    tester.view.viewInsets = FakeViewPadding(
      bottom: 200 * tester.view.devicePixelRatio,
    );
    await tester.pumpAndSettle();
    expect(focus.hasFocus, isTrue);
    return focus;
  }

  Future<void> drag(
    WidgetTester tester,
    Offset from,
    Offset by, {
    Duration hold = Duration.zero,
  }) async {
    final gesture = await tester.startGesture(from);
    await tester.pump(hold);
    for (var i = 1; i <= 10; i++) {
      await gesture.moveBy(
        by / 10,
        timeStamp: hold + Duration(milliseconds: 16 * i),
      );
      await tester.pump(const Duration(milliseconds: 16));
    }
    await gesture.up();
    await tester.pumpAndSettle();
  }

  testWidgets('sliding down into the keyboard hides it and keeps the draft', (
    tester,
  ) async {
    final focus = await mount(tester);
    await drag(tester, const Offset(400, 200), const Offset(0, 250));
    expect(focus.hasFocus, isFalse);
    expect(find.text('draft'), findsOneWidget);
  });

  testWidgets('scrolling above the keyboard keeps it', (tester) async {
    final focus = await mount(tester);
    await drag(tester, const Offset(400, 100), const Offset(0, 200));
    expect(focus.hasFocus, isTrue);
  });

  testWidgets('a selection handle next to the keyboard keeps it', (
    tester,
  ) async {
    final focus = await mount(tester);
    await drag(tester, const Offset(400, 370), const Offset(0, 100));
    expect(focus.hasFocus, isTrue);
  });

  testWidgets('a held finger that selects text keeps it', (tester) async {
    final focus = await mount(tester);
    await drag(
      tester,
      const Offset(400, 200),
      const Offset(0, 250),
      hold: const Duration(milliseconds: 700),
    );
    expect(focus.hasFocus, isTrue);
  });

  testWidgets('a sideways swipe keeps it', (tester) async {
    final focus = await mount(tester);
    await drag(tester, const Offset(200, 200), const Offset(300, 250));
    expect(focus.hasFocus, isTrue);
  });

  testWidgets('android keeps its own way', (tester) async {
    final focus = await mount(tester, platform: TargetPlatform.android);
    await drag(tester, const Offset(400, 200), const Offset(0, 250));
    expect(focus.hasFocus, isTrue);
  });
}
