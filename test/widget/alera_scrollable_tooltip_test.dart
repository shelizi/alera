import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/feedback/alera_scrollable_tooltip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

final _longMessage = List<String>.generate(
  60,
  (index) => 'Progress line $index',
).join('\n');

void main() {
  testWidgets('a short message stays an ordinary tooltip', (tester) async {
    await _pump(tester, 'Codex · Working');

    final tooltip = tester.widget<Tooltip>(find.byType(Tooltip));
    expect(tooltip.message, 'Codex · Working');
    expect(tooltip.ignorePointer, isNull);
  });

  testWidgets('a long message is capped and scrolls under the pointer', (
    tester,
  ) async {
    await _pump(tester, _longMessage);
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    addTearDown(mouse.removePointer);
    await mouse.moveTo(tester.getCenter(find.text('trigger')));
    await tester.pumpAndSettle();

    final viewport = find.byType(SingleChildScrollView);
    final shown = tester.getRect(viewport);
    expect(shown.height, lessThanOrEqualTo(268));
    expect(shown.top, greaterThanOrEqualTo(0));
    expect(shown.bottom, lessThanOrEqualTo(600));

    await mouse.moveTo(shown.center);
    await tester.pumpAndSettle();
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: shown.center,
        scrollDelta: const Offset(0, 120),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      tester.widget<SingleChildScrollView>(viewport).controller!.offset,
      120,
    );

    await mouse.moveTo(Offset.zero);
    await tester.pumpAndSettle(const Duration(seconds: 1));
    expect(viewport, findsNothing);
  });
}

Future<void> _pump(WidgetTester tester, String message) {
  return tester.pumpWidget(
    MaterialApp(
      theme: buildAleraDarkTheme(),
      home: Scaffold(
        body: Center(
          child: AleraScrollableTooltip(
            message: message,
            child: const Text('trigger'),
          ),
        ),
      ),
    ),
  );
}
