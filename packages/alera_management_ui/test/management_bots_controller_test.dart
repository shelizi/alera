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

  group('a Host that tells of changes', () {
    const chat = '00000000-0000-4000-8000-000000000002';
    late StreamController<String?> changes;
    late ManagementBotsController quiet;
    late bool promises;
    late int looks;

    setUp(() {
      changes = StreamController.broadcast();
      promises = true;
      looks = 0;
      quiet = ManagementBotsController(
        ManagementAgentClient((type, payload, timeout) async {
          if (type.endsWith('.bots')) {
            looks += 1;
            await held?.future;
            return {
              'revision': 1,
              'changesAnnounced': true,
              'bots': [
                const ManagementBot(
                  id: '00000000-0000-4000-8000-000000000001',
                  name: 'Bot',
                  purpose: '',
                  sessionIds: [chat],
                ).toJson(),
              ],
            };
          }
          return {
            'items': [
              {
                'record': {'id': chat, 'title': 'Bot'},
                if (promises) 'changesAnnounced': true,
              },
            ],
          };
        }),
        changes: changes.stream,
      );
    });
    tearDown(() async {
      quiet.dispose();
      await changes.close();
    });

    Future<int> polled(int times) async {
      final before = looks;
      for (var i = 0; i < times; i++) {
        await quiet.poll();
      }
      return looks - before;
    }

    test('is asked rarely, and one that does not at every turn', () async {
      await quiet.sync();
      expect(await polled(8), 2);
      promises = false;
      await quiet.sync();
      expect(await polled(8), 8);
    });

    test('is asked at once about its Bots only', () async {
      await quiet.sync();
      final before = looks;
      changes.add('00000000-0000-4000-8000-000000000009');
      await pumpEventQueue();
      expect(looks, before);
      changes.add(chat);
      await pumpEventQueue();
      expect(looks, before + 1);
      // The next one waits a moment and is not lost.
      changes
        ..add(chat)
        ..add(null);
      await pumpEventQueue();
      expect(looks, before + 1);
      await Future<void>.delayed(const Duration(milliseconds: 1200));
      expect(looks, before + 2);
    });

    test('is asked again when a notice comes during a look', () async {
      await quiet.sync();
      final before = looks;
      held = Completer();
      final look = quiet.sync();
      changes.add(null);
      await pumpEventQueue();
      expect(looks, before + 1);
      held!.complete();
      await look;
      expect(looks, before + 2);
    });

    test('is not asked while nobody sees the list', () async {
      await quiet.sync();
      final before = looks;
      quiet.shown = false;
      changes.add(null);
      await pumpEventQueue();
      expect(looks, before);
    });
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
