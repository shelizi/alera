import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late Object? failure;
  late int asked;
  late int told;
  late Completer<void>? held;
  late ManagementBotsController controller;

  setUp(() {
    failure = StateError('Not connected.');
    held = null;
    asked = told = 0;
    controller = ManagementBotsController(
      ManagementAgentClient((type, payload, timeout) async {
        if (!type.endsWith('.bots')) return {'items': const []};
        asked += 1;
        await held?.future;
        if (failure case final failure?) throw failure;
        return {
          'revision': 1,
          'bots': [
            const ManagementBot(
              id: '00000000-0000-4000-8000-000000000001',
              name: 'Bot',
              purpose: '',
            ).toJson(),
          ],
          'schedules': const [],
        };
      }),
    )..addListener(() => told += 1);
  });
  tearDown(() => controller.dispose());

  test('a failed first load recovers without being asked', () async {
    await controller.sync();
    expect(controller.loaded, isFalse);
    expect(controller.error, contains('Could not load Bots'));

    failure = null;
    await controller.sync();
    expect(controller.loaded, isTrue);
    expect(controller.error, isNull);
    expect(controller.bots.single.name, 'Bot');
  });

  test('trying again leaves the message alone', () async {
    await controller.sync();
    expect(told, 1);
    await controller.sync();
    expect((asked, told), (2, 1));
    expect(controller.error, isNotNull);

    controller.clearError();
    await controller.sync();
    expect(controller.error, isNull, reason: 'the user dismissed it');
    await controller.load();
    expect(controller.error, isNotNull, reason: 'the user asked');
  });

  test('an older Host is named after a Host that did not answer', () async {
    await controller.sync();
    failure = StateError('Unknown management agent request.');
    await controller.sync();
    expect(controller.error, contains('older than this app'));
  });

  test('tries do not pile up while the Host does not answer', () async {
    held = Completer();
    final tries = [for (var i = 0; i < 5; i++) controller.sync()];
    await pumpEventQueue();
    expect(asked, 1);
    held!.complete();
    await Future.wait(tries);
    expect(asked, 1);
  });
}
