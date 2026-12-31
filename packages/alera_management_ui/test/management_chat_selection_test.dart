import 'package:alera_management_ui/src/management_chat_selection.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  ManagementChatRoute route(
    String? wanted, {
    bool chosen = true,
    bool hasPages = false,
    String? only,
  }) => ManagementChatSelection().route(
    wanted,
    chosen: chosen,
    hasPages: hasPages,
    only: only,
    elsewhere: {'away'},
  );

  test('a choice goes where the conversation is shown', () {
    expect(route('a'), ManagementChatRoute.here);
    expect(route(null), ManagementChatRoute.here);
    expect(route('away'), ManagementChatRoute.shownElsewhere);
    expect(route('a', hasPages: true), ManagementChatRoute.otherPage);
    expect(route('a', hasPages: true, chosen: false), ManagementChatRoute.here);
    expect(route('b', only: 'a'), ManagementChatRoute.ignored);
    expect(route('a', only: 'a', hasPages: true), ManagementChatRoute.here);
  });

  test('what was read for an earlier choice is out of date', () {
    final selection = ManagementChatSelection()
      ..restore(only: null, remembered: 'away', elsewhere: {'away'});
    expect(selection.id, isNull);
    selection.show('a');
    final asked = selection.epoch;
    expect(selection.isCurrent('a', asked), isTrue);
    selection.invalidate();
    expect(selection.isCurrent('a', asked), isFalse);
  });
}
