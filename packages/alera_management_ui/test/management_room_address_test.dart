import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_room_address.dart';
import 'package:flutter_test/flutter_test.dart';

const ManagementRoomTarget scout = (bot: true, id: 'a', name: 'Scout');
const ManagementRoomTarget mira = (bot: true, id: 'b', name: 'Mira');

void main() {
  test('clearing the recipient keeps the project and the dropped worktree', () {
    final to = ManagementRoomAddress()
      ..target = scout
      ..alsoTo = [mira]
      ..starts = true
      ..startIn = 'tree'
      ..about = 'app'
      ..dropped = 'tree';
    to.clearRecipient();
    expect(to.recipients, isEmpty);
    expect((to.starts, to.startIn), (false, null));
    expect((to.about, to.dropped), ('app', 'tree'));
  });

  test('the names still written decide who stays', () {
    final to = ManagementRoomAddress()
      ..target = scout
      ..alsoTo = [mira];
    to.tagDeleted(['@Mira'], null);
    expect(to.recipients, [mira]);
    to.tagDeleted([], scout);
    expect(to.recipients, isEmpty);
  });
}
