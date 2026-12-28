import 'package:alera_management/alera_management.dart';
import 'package:alera_web/src/features/management/domain/path_text.dart';
import 'package:alera_web/src/features/management/domain/room_alert.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementAssignment _worker(String id, String state, int minute) => .fromJson({
  'id': id,
  'title': 'Secret task',
  'state': state,
  'agentType': 'codex',
  'workspaceName': 'main',
  'updatedAt': DateTime.utc(2026, 1, 1, 0, minute).toIso8601String(),
})!;

void main() {
  test('only work that ends without a report is told, and only once', () {
    final tracker = RoomAlertTracker();
    // What is there already is no news.
    expect(
      tracker.look([_worker('old', 'lost', 1), _worker('a', 'running', 2)]),
      isEmpty,
    );
    final lost = _worker('a', 'lost', 3);
    expect(tracker.look([lost]).single.id, 'a');
    expect(tracker.look([lost]), isEmpty);
    expect(tracker.look([_worker('b', 'reported', 4)]), isEmpty);
    // It failed before anybody saw it running.
    expect(tracker.look([_worker('c', 'failed', 5)]).single.id, 'c');
    // Work from before that comes into the list later.
    expect(tracker.look([_worker('d', 'failed', 2)]), isEmpty);
  });

  test('an alert does not name the task', () {
    final alert = roomAlertOf(
      _worker('a', 'failed', 1),
      (source, [values = const {}]) => '$source $values',
    );
    expect('${alert.title} ${alert.body}', isNot(contains('Secret')));
  });

  test('paths are whole and quoted where they need it', () {
    expect(wholePath(r'C:\app\', 'lib/a.dart'), r'C:\app\lib\a.dart');
    expect(wholePath('/srv/app', 'lib/a.dart'), '/srv/app/lib/a.dart');
    expect(wholePath('/srv/app', '/tmp/a'), '/tmp/a');
    expect(wholePath(null, 'a'), 'a');
    final draft = insertPath(
      const TextEditingValue(
        text: 'read this',
        selection: TextSelection.collapsed(offset: 4),
      ),
      'a b',
    );
    expect(draft.text, 'read `a b` this');
    expect(draft.selection.baseOffset, 10);
  });
}
