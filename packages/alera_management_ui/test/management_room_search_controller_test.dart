import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_room_search_controller.dart';
import 'package:alera_management_ui/src/management_room_search_state.dart';
import 'package:alera_management_ui/src/management_rooms_controller.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('only the answer to the last question counts', () async {
    final answers = <Completer<ManagementJson>>[];
    final rooms = ManagementRoomsController(
      ManagementAgentClient((method, payload, _) {
        if (!method.endsWith('searchRoomMessages')) {
          return Future.value(<String, Object?>{});
        }
        answers.add(Completer());
        return answers.last.future;
      }),
      const Stream.empty(),
    );
    final state = ManagementRoomSearchState();
    var shown = 0;
    final search = ManagementRoomSearchController(rooms, state)
      ..onNewAnswer = () => shown++;

    state.text.text = 'first';
    final first = search.search();
    state.text.text = 'second';
    final second = search.search();
    answers.last.complete({'messages': <Object?>[], 'hasMore': true});
    await second;
    expect(shown, 1);
    answers.first.completeError(StateError('gone'));
    await first;
    expect(shown, 1);
    expect(
      (search.failed, search.loading, state.hasMore),
      (false, false, true),
    );

    // Nothing to look for asks nothing and drops what was found.
    state.text.clear();
    await search.search();
    expect(state.found, isNull);
    expect(answers, hasLength(2));

    search.dispose();
    state.dispose();
    rooms.dispose();
  });

  test('a choice that was not kept leaves where to read on', () async {
    final rooms = ManagementRoomsController(
      ManagementAgentClient(
        (method, payload, _) => method.endsWith('setRoomSearchFuzzy')
            ? Future.error(StateError('gone'))
            : Future.value(<String, Object?>{}),
      ),
      const Stream.empty(),
    );
    final state = ManagementRoomSearchState()
      ..fuzzy = true
      ..searchSnapshot = 7
      ..nextSearchOffset = 2;
    final search = ManagementRoomSearchController(rooms, state);
    await search.setFuzzy(false);
    expect((state.fuzzy, search.fuzzyFailed), (true, true));
    expect((state.searchSnapshot, state.nextSearchOffset), (7, 2));
    search.dispose();
    state.dispose();
    rooms.dispose();
  });

  test('a page that arrived meanwhile is not read again', () async {
    final page = Completer<ManagementJson>();
    final choice = Completer<ManagementJson>();
    final rooms = ManagementRoomsController(
      ManagementAgentClient((method, payload, _) {
        if (method.endsWith('searchRoomMessages')) return page.future;
        if (method.endsWith('setRoomSearchFuzzy')) return choice.future;
        return Future.value(<String, Object?>{});
      }),
      const Stream.empty(),
    );
    final state = ManagementRoomSearchState()
      ..fuzzy = true
      ..found = []
      ..searchSnapshot = 7
      ..nextSearchOffset = 2;
    state.text.text = 'plan';
    final search = ManagementRoomSearchController(rooms, state);
    final more = search.search(more: true);
    final toggled = search.setFuzzy(false);
    page.complete({
      'messages': <Object?>[],
      'hasMore': true,
      'searchSnapshot': 7,
      'nextSearchOffset': 4,
    });
    await more;
    choice.completeError(StateError('gone'));
    await toggled;
    expect((state.searchSnapshot, state.nextSearchOffset), (7, 4));
    search.dispose();
    state.dispose();
    rooms.dispose();
  });
}
