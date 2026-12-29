import 'package:alera/src/features/agent_status/domain/agent_activity.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final json = <String, Object?>{
    'tabId': 'tab-1',
    'sessionId': 'session-1',
    'agentType': AgentType.claude.key,
    'finishedAt': 100,
    'readAt': 40,
    'clearedAt': 30,
    'interrupted': true,
    'assigned': true,
    'preview': 'Done',
  };

  test('reads what the Host sends', () {
    final entry = AgentActivityEntry.decode(json)!;
    expect(entry.tabId, 'tab-1');
    expect(entry.sessionId, 'session-1');
    expect(entry.agentType, AgentType.claude);
    expect((entry.finishedAt, entry.readAt, entry.clearedAt), (100, 40, 30));
    expect(entry.interrupted, isTrue);
    expect(entry.assigned, isTrue);
    expect(entry.preview, 'Done');
    expect(entry.unread, isTrue);
    expect(entry.cleared, isFalse);
  });

  test('uses defaults for missing extras and refuses a broken entry', () {
    final entry = AgentActivityEntry.decode(<String, Object?>{
      'tabId': 'tab-1',
      'sessionId': 'session-1',
      'agentType': AgentType.codex.key,
      'finishedAt': 100,
      'readAt': 'soon',
      'preview': 7,
    })!;
    expect((entry.readAt, entry.clearedAt, entry.preview), (0, 0, ''));
    expect(entry.interrupted, isFalse);
    expect(entry.assigned, isFalse);

    expect(AgentActivityEntry.decode('entry'), isNull);
    for (final key in <String>[
      'tabId',
      'sessionId',
      'agentType',
      'finishedAt',
    ]) {
      expect(
        AgentActivityEntry.decode(<String, Object?>{...json}..remove(key)),
        isNull,
        reason: key,
      );
    }
  });

  test('marks a turn like the Host does', () {
    final entry = AgentActivityEntry.decode(json)!;

    final read = entry.marked(AgentActivityMark.read, 100);
    expect(read.unread, isFalse);
    expect(read.preview, 'Done');
    expect(read.marked(AgentActivityMark.unread, 100).unread, isTrue);
    // An older turn neither goes back nor marks the newer one.
    expect(read.marked(AgentActivityMark.unread, 90).unread, isFalse);
    expect(entry.marked(AgentActivityMark.read, 20).readAt, 40);
    expect(entry.marked(AgentActivityMark.read, 90).unread, isTrue);

    final cleared = entry.marked(AgentActivityMark.clear, 500);
    expect((cleared.readAt, cleared.clearedAt), (100, 100));
    expect(cleared.cleared, isTrue);
  });
}
