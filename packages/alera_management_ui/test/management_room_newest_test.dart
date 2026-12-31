import 'dart:convert';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_room_accepted.dart';
import 'package:flutter_test/flutter_test.dart';

typedef Json = Map<String, Object?>;

List<Json> objects(Object? list) => (list! as List<Object?>).cast<Json>();

/// The newest entries and last reports among these messages, by their IDs.
(Set<String>, Set<String>) judged(List<Json> messages, List<Json> workers) {
  final read = [
    for (final (at, each) in messages.indexed)
      ManagementRoomMessage.fromJson({
        'sequence': at + 1,
        'projectId': 'p',
        'author': 'bot',
        'authorName': 'Scout',
        'text': 'Ran all tests. They pass.',
        'createdAt': '2026-12-31T00:00:00Z',
        ...each,
      })!,
  ];
  final known = {
    for (final each in workers)
      each['id']: ManagementAssignment.fromJson({
        ...each,
        'title': 'Fix',
        'projectId': 'p',
      })!,
  };
  ManagementAssignment? worker(String? id) => known[id];
  final accepted = ManagementRoomAccepted(read, worker);
  final ids = {for (final message in read) message.id};
  return (
    managementRoomNewest(read, accepted).values.toSet(),
    managementRoomLastReports(read, worker).values.toSet().intersection(ids),
  );
}

void main() {
  final cases = objects(
    jsonDecode(
      File('../../test/fixtures/room_message_state/newest.json')
          .readAsStringSync(),
    ),
  );

  /// Loads from every message on, as older pages come one by one.
  void check(Json each, List<Json> workers) {
    final messages = objects(each['messages']);
    final expected = each['expect']! as Json;
    final folded = (each['folded'] ?? const <String, Object?>{}) as Json;
    for (var from = 0; from < messages.length; from++) {
      final loaded = messages.sublist(from);
      final ids = {for (final message in loaded) message['id']! as String};
      final (newest, reports) = judged(loaded, workers);
      final reason = '${each['name']} from $from';
      expect(newest, {
        for (final place in (expected['newest']! as List).cast<String>())
          if (ids.contains(place))
            place
          else
            // Without its card an acceptance stands for itself.
            for (final entry in folded.entries)
              if (entry.value == place && ids.contains(entry.key)) entry.key,
      }, reason: reason);
      expect(reports, {
        for (final id in (expected['lastReport']! as List).cast<String>())
          if (ids.contains(id)) id,
      }, reason: reason);
    }
  }

  test('loading page by page judges as loading all does', () {
    for (final each in cases) {
      check(each, objects(each['workers']));
    }
  });

  test('an older Host is judged from the messages', () {
    for (final each in cases.where((each) => each['needsHost'] != true)) {
      check(each, [
        for (final worker in objects(each['workers']))
          {...worker}..remove('reportMessageId'),
      ]);
    }
  });
}
