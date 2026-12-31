import 'package:alera_management_ui/src/management_busy_motion.dart';
import 'package:alera_management_ui/src/management_room_working.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

Widget _busy({bool enabled = true, bool still = false}) => MediaQuery(
  data: MediaQueryData(disableAnimations: still),
  child: Directionality(
    textDirection: TextDirection.ltr,
    child: TickerMode(
      enabled: enabled,
      child: const ManagementBusyGround(
        color: Colors.blue,
        moves: true,
        child: Row(
          children: [
            ManagementBusySpinner(color: Colors.blue),
            ManagementBusyDots(color: Colors.blue),
          ],
        ),
      ),
    ),
  ),
);

void main() {
  testWidgets('touch hides busy dots without changing desktop marks', (
    tester,
  ) async {
    for (final (touch, expected) in [
      (true, findsNothing),
      (false, findsOneWidget),
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(body: ManagementBusyMark(touch: touch)),
        ),
      );
      expect(find.byType(ManagementBusyDots), expected);
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('work moves with few frames, and only while it is seen', (
    tester,
  ) async {
    final pulse = ManagementBusyPulse.instance;
    double at() => pulse.at(const Duration(seconds: 60));
    await tester.pumpWidget(_busy());
    final before = at();
    expect(tester.binding.hasScheduledFrame, isFalse);
    await tester.pump(const Duration(milliseconds: 119));
    expect(at(), before);
    await tester.pump(const Duration(milliseconds: 1));
    expect(at(), isNot(before));
    for (final still in [_busy(enabled: false), _busy(still: true)]) {
      await tester.pumpWidget(still);
      final stopped = at();
      await tester.pump(const Duration(seconds: 1));
      expect(at(), stopped);
      await tester.pumpWidget(_busy());
    }
    await tester.pumpWidget(const SizedBox());
    final stopped = at();
    await tester.pump(const Duration(seconds: 1));
    expect(at(), stopped);
  });
}
