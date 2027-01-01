import 'dart:async';
import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

/// The queue of what is sent, through what the controller offers.
Future<ManagementRoomsController> _open(Rooms rooms) async {
  final controller = ManagementRoomsController(
    ManagementAgentClient(
      (method, payload, _) async =>
          rooms.host.answers[method.split('.').last]!(payload),
    ),
    rooms.changes.stream,
  )..open('');
  await pumpEventQueue();
  return controller;
}

Rooms _rooms() => Rooms()..say('Hello there', id: 'one');

const _codex = (bot: false, id: 'codex', name: 'Codex');
const _scout = (bot: true, id: bot, name: 'Scout');

void _away(ManagementRoomsController controller) =>
    controller.hold(offline: true, forbidden: false);

Future<void> _back(ManagementRoomsController controller) async {
  controller.hold(offline: false, forbidden: false);
  await pumpEventQueue();
}

void main() {
  test('starting an Agent is never queued', () async {
    final rooms = _rooms();
    final controller = await _open(rooms);
    _away(controller);
    expect(
      controller.post('go', project: 'app', target: _codex, startIn: 'main'),
      isFalse,
    );
    await _back(controller);
    expect(rooms.started, isEmpty);
    expect(rooms.posted, isEmpty);
    controller.dispose();
  });

  test('a start without an answer is not sent again by itself', () async {
    final rooms = _rooms();
    final controller = await _open(rooms);
    var tried = 0;
    rooms.host.answers['startRoomWorker'] = (_) {
      tried++;
      throw ManagementUnanswered('Mobile runtime client closed.');
    };
    controller.post('go', project: 'app', target: _codex, startIn: 'main');
    await pumpEventQueue();
    _away(controller);
    await _back(controller);
    expect(tried, 1);
    expect(controller.messages.last.text, 'go');
    controller.dispose();
  });

  test('what the Host refused stays until the user asks again', () async {
    final rooms = _rooms();
    final controller = await _open(rooms);
    final answer = rooms.host.answers['postRoomMessage']!;
    var tried = 0;
    rooms.host.answers['postRoomMessage'] = (_) {
      tried++;
      throw StateError('The recipient is gone.');
    };
    controller.post('no', project: 'app');
    await pumpEventQueue();
    _away(controller);
    await _back(controller);
    expect(tried, 1);
    final failed = controller.messages.last;
    expect(failed.delivery, ManagementRoomDelivery.failed);
    rooms.host.answers['postRoomMessage'] = answer;
    await controller.retry(failed);
    await pumpEventQueue();
    expect(rooms.posted.single['messageId'], failed.id);
    controller.dispose();
  });

  // The words of such an error do not say whether the Host has the message.
  test('an error nobody reads is tried again with the same ID', () async {
    final rooms = _rooms();
    final controller = await _open(rooms);
    final answer = rooms.host.answers['postRoomMessage']!;
    final tried = <Object?>[];
    rooms.host.answers['postRoomMessage'] = (request) {
      tried.add(request['messageId']);
      throw StateError('database is locked');
    };
    controller.post('maybe', project: 'app');
    await pumpEventQueue();
    rooms.host.answers['postRoomMessage'] = answer;
    _away(controller);
    await _back(controller);
    expect(rooms.posted.single['messageId'], tried.single);
    controller.dispose();
  });

  test('a file and what is answered go out once after a reconnect', () async {
    final rooms = _rooms()
      ..extra = {
        'features': ['attachments'],
      };
    var uploads = 0;
    rooms.host.answers['uploadAttachment'] = (request) {
      uploads++;
      return {'name': request['name']};
    };
    final controller = await _open(rooms);
    _away(controller);
    controller.post(
      'look',
      project: '',
      target: _scout,
      replyTo: 'one',
      attachments: [
        ManagementAttachment(name: 'a.txt', bytes: Uint8List.fromList([1])),
      ],
    );
    expect(controller.messages.last.quote?.text, 'Hello there');
    await _back(controller);
    _away(controller);
    await _back(controller);
    expect(uploads, 1);
    expect(rooms.posted.single['replyTo'], 'one');
    expect(rooms.posted.single['text'], 'look');
    controller.dispose();
  });

  test('a link lost while one is on its way keeps both apart', () async {
    final rooms = _rooms();
    final controller = await _open(rooms);
    final answer = rooms.host.answers['postRoomMessage']!;
    final held = Completer<void>();
    final tried = <Object?>[];
    rooms.host.answers['postRoomMessage'] = (request) async {
      tried.add(request['messageId']);
      await held.future;
      throw ManagementUnanswered('Mobile runtime client closed.');
    };
    controller.post('first', project: 'app');
    controller.post('second', project: 'app');
    await pumpEventQueue();
    _away(controller);
    held.complete();
    await pumpEventQueue();
    expect(tried, hasLength(1));
    rooms.host.answers['postRoomMessage'] = answer;
    await _back(controller);
    expect(
      [for (final post in rooms.posted) post['text']],
      ['first', 'second'],
    );
    expect(rooms.posted.first['messageId'], tried.single);
    controller.dispose();
  });

  test('what waits leaves through the newest connection, once', () async {
    final before = _rooms();
    final after = _rooms();
    final controller = await _open(before);
    _away(controller);
    controller.post('later', project: 'app');
    controller.client = ManagementAgentClient(
      (method, payload, _) async =>
          after.host.answers[method.split('.').last]!(payload),
    );
    await _back(controller);
    expect(before.posted, isEmpty);
    expect(after.posted.single['text'], 'later');
    controller.dispose();
  });
}
