import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_room_read_marks.dart';
import 'package:alera_management_ui/src/management_room_work_actions.dart';
import 'package:flutter_test/flutter_test.dart';

final _client = ManagementAgentClient(
  (method, payload, _) => Future.value(<String, Object?>{}),
);

ManagementRoomMessage _message(int sequence) => ManagementRoomMessage.fromJson({
  'id': 'm$sequence',
  'sequence': sequence,
  'projectId': 'app',
  'author': 'bot',
  'text': '$sequence',
})!;

void main() {
  test('what was read here counts before the Host confirms it', () {
    final marks = ManagementRoomReadMarks(
      client: () => _client,
      readInAll: () => 0,
      readIn: (_) => 1,
      unreadShown: () => 2,
    );
    final messages = [_message(1), _message(2), _message(3)];
    expect(marks.firstUnread(messages), 'm2');
    marks.markRead('app', messages[1]);
    expect(marks.firstUnread(messages), 'm3');
  });

  test('a button works once until the messages were read again', () async {
    final reading = Completer<void>();
    final told = <String>[];
    Future<bool> act(
      FutureOr<void> Function() action,
      String failure, {
      bool reasons = false,
    }) async {
      await action();
      return true;
    }

    final work = ManagementRoomWorkActions(
      client: () => _client,
      act: act,
      confirmed: (_, _, send) async {
        await send(false);
        return true;
      },
      notify: () => told.add('told'),
      refresh: () {},
      reload: () => reading.future,
    );
    final item = ManagementAssignment.fromJson({
      'id': 'work',
      'title': 'Fix',
      'state': 'reported',
      'projectId': 'app',
    })!;
    final first = work.finish(item);
    expect(await work.finish(item), isFalse);
    await Future<void>.delayed(Duration.zero);
    expect((work.isAccepting('work'), told.length), (true, 1));
    reading.complete();
    expect(await first, isTrue);
    expect((work.isAccepting('work'), told.length), (false, 2));
  });
}
