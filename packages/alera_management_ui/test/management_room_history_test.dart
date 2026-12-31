import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_room_history.dart';
import 'package:flutter_test/flutter_test.dart';

/// The messages [first] to [last], as a page.
ManagementRoomPage _page(int first, int last) => ManagementRoomPage.fromJson({
  'messages': [
    for (var sequence = first; sequence <= last; sequence++)
      {
        'id': 'm$sequence',
        'sequence': sequence,
        'projectId': 'app',
        'author': 'user',
        'text': '$sequence',
      },
  ],
  'hasMore': first > 1,
});

void main() {
  List<int> sequences(ManagementRoomHistory history) => [
    for (final message in history.messages) message.sequence,
  ];

  test('older messages are read once, and dropped in another view', () async {
    final answers = <Completer<ManagementRoomPage>>[];
    var told = 0;
    final history = ManagementRoomHistory(
      read: ([before]) {
        answers.add(Completer());
        return answers.last.future;
      },
      maxPages: () => 3,
      learn: (_) {},
      changed: () => told++,
    );
    history.take(_page(5, 6), const []);
    final first = history.loadOlder();
    final second = history.loadOlder();
    expect(answers, hasLength(1));
    answers.last.complete(_page(3, 4));
    await first;
    await second;
    expect(sequences(history), [3, 4, 5, 6]);
    expect((history.hasMore, told), (true, 1));

    final late = history.loadOlder();
    history.restart(null);
    answers.last.complete(_page(1, 2));
    await late;
    expect(history.messages, isEmpty);
    expect(told, 1);
  });

  test('what was missed between is read, unless it is too much', () async {
    var pages = 3;
    final history = ManagementRoomHistory(
      read: ([before]) async => _page(before! - 2, before - 1),
      maxPages: () => pages,
      learn: (_) {},
      changed: () {},
    );
    history.take(_page(1, 2), const []);
    final newest = _page(7, 8);
    history.take(newest, await history.missed(newest, asked: history.view));
    expect(sequences(history), [1, 2, 3, 4, 5, 6, 7, 8]);

    pages = 1;
    final far = _page(19, 20);
    history.take(far, await history.missed(far, asked: history.view));
    expect(sequences(history), [19, 20]);
    expect(history.hasMore, isTrue);
  });
}
