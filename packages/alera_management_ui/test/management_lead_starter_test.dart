import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

void main() {
  late Rooms rooms;
  late List<ManagementJson> made;
  late bool agent;

  setUp(() {
    agent = true;
    made = [];
    rooms = Rooms()
      ..extra = {
        'features': ['ensureLead'],
      };
    rooms.host.answers['ensureRoomLead'] = (request) {
      made.add(request);
      if (!agent) return {'lead': null};
      rooms.leadSettings = {
        'id': bot,
        'name': request['name'],
        'provider': 'claude',
        'archived': false,
      };
      return {'lead': rooms.leadSettings};
    };
  });

  Future<ManagementLeadStarter> start(WidgetTester tester) async {
    final starter = ManagementLeadStarter(
      rooms.host.client,
      locale: const Locale('en'),
    );
    addTearDown(starter.dispose);
    await starter.look();
    return starter;
  }

  testWidgets('an app gives the chat its lead once', (tester) async {
    await start(tester);
    expect(made.single['name'], 'Lead');
    await tester.pump(const Duration(minutes: 20));
    expect(made, hasLength(1));
  });

  testWidgets('a lead that was archived stays as it is', (tester) async {
    rooms.leadSettings = {'id': bot, 'name': 'Old', 'archived': true};
    await start(tester);
    await tester.pump(const Duration(minutes: 20));
    expect(made, isEmpty);
  });

  testWidgets('without an Agent it looks again, less and less', (tester) async {
    agent = false;
    await start(tester);
    await tester.pump(const Duration(seconds: 14));
    expect(made, hasLength(1));
    for (var i = 0; i < 4; i++) {
      await tester.pump(const Duration(seconds: 15));
    }
    expect(made, hasLength(5));
    await tester.pump(const Duration(seconds: 44));
    expect(made, hasLength(5));
    agent = true;
    await tester.pump(const Duration(seconds: 3));
    expect(made, hasLength(6));
    await tester.pump(const Duration(minutes: 20));
    expect(made, hasLength(6));
  });

  testWidgets('an older Host is not asked to make one', (tester) async {
    rooms.extra = const {};
    final starter = await start(tester);
    expect(made, isEmpty);
    starter.dispose();
  });
}
