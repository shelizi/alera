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
}
