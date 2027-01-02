import 'package:alera_management_ui/src/management_room_chain.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('goes on to the next question and keeps the shown one otherwise', () {
    final chain = ManagementRoomQuestionChain()..toggle('a', ['a', 'b']);
    expect(chain.update(['a', 'b', 'c']), isFalse);
    expect(chain.current, 'a');
    expect(chain.ids, ['a', 'b', 'c']);
    expect(chain.update(['b', 'c']), isTrue);
    expect(chain.current, 'b');
    chain.show('a', ['b', 'c']);
    expect(chain.update(['b', 'c']), isFalse);
    expect(chain.current, 'a');
    chain.show('c', ['b', 'c']);
    expect(chain.update(['b']), isTrue);
    expect(chain.current, 'b');
    chain.update([]);
    expect(chain.current, isNull);
  });

  testWidgets('a second click does not reach the card that came by itself', (
    tester,
  ) async {
    var presses = 0;
    Widget card(String current, [int advances = 0]) => MaterialApp(
      home: Scaffold(
        body: ManagementRoomChainCard(
          ids: const ['a', 'b'],
          current: current,
          advances: advances,
          onShow: (_) {},
          child: TextButton(
            onPressed: () => presses++,
            child: const Text('Send'),
          ),
        ),
      ),
    );
    await tester.pumpWidget(card('a'));
    await tester.pumpWidget(card('b', 1));
    await tester.tap(find.text('Send'), warnIfMissed: false);
    expect(presses, 0);
    await tester.pump(ManagementRoomChainCard.hold);
    await tester.tap(find.text('Send'));
    expect(presses, 1);
    // One the user picked can be pressed at once.
    await tester.pumpWidget(card('a', 1));
    await tester.tap(find.text('Send'));
    expect(presses, 2);
  });
}
