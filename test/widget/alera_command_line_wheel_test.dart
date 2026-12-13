import 'package:alera/src/design_system/surfaces/alera_command_line.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('single-line commands scroll horizontally with a mouse wheel', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Center(
            child: SizedBox(
              width: 180,
              child: AleraCommandLine(
                command: 'alera workspace list ${'--long-argument ' * 30}',
                singleLine: true,
              ),
            ),
          ),
        ),
      ),
    );
    final scroll = find.descendant(
      of: find.byType(AleraCommandLine),
      matching: find.byType(SingleChildScrollView),
    );
    final position = tester
        .state<ScrollableState>(
          find.descendant(of: scroll, matching: find.byType(Scrollable)).first,
        )
        .position;
    expect(position.maxScrollExtent, greaterThan(40));
    expect(position.pixels, 0);
    final pointer = TestPointer(1, PointerDeviceKind.mouse);
    pointer.hover(tester.getCenter(scroll));
    await tester.sendEventToBinding(pointer.scroll(const Offset(0, 40)));
    await tester.pump();
    expect(position.pixels, 40);
  });
}
