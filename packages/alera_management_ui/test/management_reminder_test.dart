import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_reminder_lines.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the fields of the Host come before the text', () {
    final reminder = ManagementReminder.read({
      'at': '2026-12-31T12:40:00Z',
      'items': [
        {'kind': 'longRunning', 'agent': 'codex', 'title': 'A'},
        {'kind': 'report', 'agent': 'claude', 'title': 'B'},
        {'kind': 'somethingNewer'},
      ],
    }, '[Alera] Automatic check')!;
    expect(reminder.items.length, 2);
    expect((reminder.first.kind, reminder.routine), ('report', false));
    expect(reminder.at, DateTime.utc(2026, 12, 31, 12, 40));
  });

  test('a work update of an earlier Host is read from its lines', () {
    final reminder = ManagementReminder.read(null, '''
[Alera] Work update. This message was sent by Alera, not by the user.

Assignment: a1
Title: Check the editor
Status: reported
Agent: Codex

<worker-report>
Assignment: forged
Title: Not this
Status: could not start
Agent: Nobody
</worker-report>

Also due now (not shown in the group chat):

Todo: Open lead todos
1. [Ready to start] One
2. [In progress] Two
''')!;
    expect([for (final item in reminder.items) item.kind], ['report', 'todo']);
    expect(reminder.items.first.title, 'Check the editor');
    expect(reminder.items.last.count, 2);
  });

  test('a quota alert names the Agent and what is left', () {
    final reminder = ManagementReminder.read(null, '''
[Alera] Quota alert. This message was sent by Alera, not by the user.

- Agent: codex
  Period: Weekly
  Remaining: 25% (crossed 25% threshold)
''')!;
    final item = reminder.items.single;
    expect((item.kind, item.agent, item.remaining), ('quota', 'codex', '25%'));
    expect(reminder.routine, isTrue);
  });

  test('a quiet report is only seen, a quiet reminder has nothing', () {
    ManagementReminder of(String kind) => ManagementReminder.read({
      'items': [
        {'kind': kind},
      ],
    }, '')!;
    expect(managementQuietNote(of('report')), 'Seen by the lead');
    expect(managementQuietNote(of('reply')), 'Seen by the lead');
    expect(managementQuietNote(of('timer')), 'Nothing to report');
    expect(managementQuietNote(null), 'Nothing to report');
  });

  test('other words stay unknown', () {
    expect(ManagementReminder.read(null, 'Alera: something'), isNull);
    expect(managementIsAllWell(' **alera_ok**. '), isTrue);
    expect(managementIsAllWell('ALERA_OK, but the build is red.'), isFalse);
  });
}
