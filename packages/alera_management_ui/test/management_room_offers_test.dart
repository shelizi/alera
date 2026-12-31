import 'package:alera_management_ui/src/management_room_offers.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementRoomOffer _offer(String id, {String? closed}) =>
    ManagementRoomOffer(target: (bot: false, id: id, name: id), closed: closed);

void main() {
  test('the selection passes over what cannot be chosen', () {
    final offers = ManagementRoomOffers()
      ..offered = [_offer('a'), _offer('b', closed: 'gone'), _offer('c')];
    offers.move(1);
    expect(offers.selected, 2);
    offers.move(1);
    expect(offers.selected, 0);
    offers.move(-1);
    expect(offers.selected, 2);
    offers.dismiss();
    expect(offers.offered, isEmpty);
    offers.move(1);
  });
}
