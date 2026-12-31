import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_chat_finder.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementMessage _message(String key, String text) =>
    ManagementMessage('user', text, key: key);

void main() {
  testWidgets('earlier pages are read until there are none', (tester) async {
    var messages = [_message('2', 'nothing')];
    var earlier = 1;
    final shown = <String>[];
    final finder = ManagementChatFinder(
      messages: () => messages,
      hasEarlier: () => earlier > 0,
      position: () => earlier,
      canRead: () => true,
      loadEarlier: () async {
        earlier = 0;
        messages = [_message('1', 'the plan'), ...messages];
      },
      show: shown.add,
      changed: () {},
      alive: () => true,
    );
    finder.open();
    // The field takes the focus after a frame.
    tester.binding.scheduleFrame();
    finder.text.text = 'plan';
    await tester.pump();
    expect((finder.current, finder.readingEarlier), ('1', false));
    expect(shown, ['1']);
    finder.step(1);
    expect(shown, ['1', '1']);
    finder.close();
    expect((finder.isOpen, finder.current), (false, null));
    finder.dispose();
  });
}
