import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_changed_files.dart';
import 'package:alera_management_ui/src/management_follow_scroll.dart';
import 'package:alera_management_ui/src/management_text_reveal.dart';
import 'package:alera_management_ui/src/management_transcript_rows.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

ManagementMessage tool(String key, [String status = 'completed']) =>
    ManagementMessage(
      'tool',
      key,
      key: key,
      tool: ManagementToolCall(
        key: key,
        id: key,
        statuses: [status],
        updates: 1,
      ),
    );
ManagementMessage said(String kind, String key) =>
    ManagementMessage(kind, key, key: key);
ManagementMessage ended(String key, String reason, [int? seconds]) =>
    ManagementMessage(
      'status',
      reason,
      key: key,
      turnEnd: reason,
      turnElapsed: seconds == null ? null : Duration(seconds: seconds),
    );
List<String> shape(List<ManagementTranscriptRow> rows) => [
  for (final row in rows) '${row.kind.name} ${row.start}-${row.end}',
];

ManagementMessage sent(String key, String kind) => ManagementMessage(
  'notice',
  'words',
  key: key,
  reminder: ManagementReminder([ManagementReminderItem(kind)]),
);

void main() {
  test('a turn with nothing to tell is one line, several of them too', () {
    final messages = [
      sent('g:1', 'longRunning'),
      tool('g:2'),
      said('assistant', 'g:3'),
      ended('g:4', 'end_turn'),
      sent('g:5', 'timer'),
      ManagementMessage('assistant', '**ALERA_OK**', key: 'g:6'),
      ended('g:7', 'end_turn'),
    ];
    final quiet = [
      sent('g:1', 'longRunning'),
      ManagementMessage('assistant', 'ALERA_OK', key: 'g:3'),
      ended('g:4', 'end_turn', 15),
      ...messages.sublist(4),
    ];
    expect(shape(managementTranscriptRows(quiet)), ['routines 0-6']);
    final open = managementTranscriptRows(
      quiet,
      openTurns: {'group-routine-g:1', 'routine-g:1'},
    );
    expect(shape(open), [
      'routines 0-6',
      'routine 0-3',
      'reminder 0-1',
      'routine 3-6',
    ]);
    // An answer with something to tell stays as it is.
    expect(
      managementTranscriptRows(messages).first.kind,
      ManagementRowKind.message,
    );
  });

  test('a report and a message of the user are never folded together', () {
    ManagementMessage ok(String key) =>
        ManagementMessage('assistant', 'ALERA_OK', key: key);
    final rows = managementTranscriptRows([
      sent('g:1', 'timer'),
      ok('g:2'),
      ended('g:3', 'end_turn'),
      sent('g:4', 'report'),
      ok('g:5'),
      ended('g:6', 'end_turn'),
      said('user', 'g:7'),
      ok('g:8'),
      ended('g:9', 'end_turn'),
    ]);
    expect(shape(rows), [
      'routine 0-3',
      'routine 3-6',
      'message 6-7',
      'message 7-8',
    ]);
  });

  test('a finished turn shows its answer and folds the work before it', () {
    final messages = [
      said('user', 'g:1'),
      said('assistant', 'g:2'),
      tool('g:3'),
      tool('g:4', 'failed'),
      said('assistant', 'g:5'),
      said('status', 'g:6'),
      ended('g:7', 'end_turn', 32),
    ];
    final closed = managementTranscriptRows(messages);
    expect(shape(closed), [
      'message 0-1',
      'turn 1-6',
      'message 4-5',
      'message 5-6',
    ]);
    expect(closed[1].elapsed, const Duration(seconds: 32));
    expect(closed[2].endsAnswer, isTrue);
    final open = managementTranscriptRows(messages, openTurns: {'turn-g:7'});
    expect(shape(open), [
      'message 0-1',
      'turn 1-6',
      'message 1-2',
      'tools 2-4',
      'message 4-5',
      'message 5-6',
    ]);
    expect({for (final row in open) row.key}.length, open.length);
  });

  test('the steps after an answer fold with those before it', () {
    final messages = [
      said('user', 'g:1'),
      tool('g:2'),
      said('assistant', 'g:3'),
      tool('g:4'),
      ended('g:5', 'cancelled', 4),
    ];
    final closed = managementTranscriptRows(messages);
    expect(shape(closed), ['message 0-1', 'turn 1-4', 'message 2-3']);
    expect(closed[1].state, ManagementTurnState.interrupted);
    expect(shape(managementTranscriptRows(messages, openTurns: {'turn-g:5'})), [
      'message 0-1',
      'turn 1-4',
      'tools 1-2',
      'message 2-3',
      'tools 3-4',
    ]);
  });

  test('thoughts between calls belong to the same run', () {
    final messages = [
      said('user', 'g:1'),
      said('thought', 'g:2'),
      tool('g:3'),
      said('thought', 'g:4'),
      tool('g:5'),
      said('thought', 'g:6'),
    ];
    expect(shape(managementTranscriptRows(messages)), [
      'message 0-1',
      'message 1-2',
      'tools 2-5',
      'message 5-6',
    ]);
    // The activity line stands for the last thought of a running turn.
    final live = managementTranscriptRows(messages, live: true);
    expect(shape(live), [
      'message 0-1',
      'turn 1-1',
      'message 1-2',
      'tools 2-5',
    ]);
    expect(live[1].state, ManagementTurnState.running);
    expect(live.last.live, isTrue);
    expect(live.any((row) => row.endsAnswer), isFalse);
  });

  test('changed files of a turn follow its answer once', () {
    ManagementMessage edit(String key) => ManagementMessage(
      'tool',
      key,
      key: key,
      tool: ManagementToolCall(
        key: key,
        id: key,
        statuses: ['completed'],
        updates: 1,
        files: const [ManagementFileChange('a.dart', 2, 1)],
      ),
    );
    final messages = [
      said('user', 'g:1'),
      edit('g:2'),
      edit('g:3'),
      said('assistant', 'g:4'),
      ended('g:5', 'end_turn', 3),
    ];
    expect(shape(managementTranscriptRows(messages)), [
      'message 0-1',
      'turn 1-4',
      'message 3-4',
      'changes 1-4',
    ]);
    final file = managementChangedFiles(messages).single;
    expect((file.file.added, file.file.removed), (4, 2));
    expect(file.calls, hasLength(2));
  });

  test('running turns hide nothing, answerless ones fold whole', () {
    expect(
      shape(
        managementTranscriptRows([
          said('user', 'g:1'),
          tool('g:2'),
          said('assistant', 'g:3'),
        ]),
      ),
      ['message 0-1', 'tools 1-2', 'message 2-3'],
    );
    expect(
      shape(
        managementTranscriptRows([
          said('user', 'g:1'),
          tool('g:2'),
          said('assistant', 'g:3'),
          ended('g:4', 'cancelled', 4),
        ]),
      ),
      ['message 0-1', 'turn 1-3', 'message 2-3'],
    );
    expect(
      shape(
        managementTranscriptRows([
          said('user', 'g:1'),
          tool('g:2'),
          ended('g:3', 'end_turn'),
        ]),
      ),
      ['message 0-1', 'turn 1-2'],
    );
    expect(
      shape(
        managementTranscriptRows([
          said('user', 'g:1'),
          said('assistant', 'g:2'),
          ended('g:3', 'refusal', 2),
        ]),
      ),
      ['message 0-1', 'turn 1-2', 'message 1-2', 'message 2-3'],
    );
  });

  test('tool runs are bounded and never mix generations', () {
    final rows = managementTranscriptRows([
      for (var i = 0; i < 30; i++) tool('g:$i'),
      tool('h:1'),
      tool('bad'),
      tool('bad2'),
    ]);
    expect(rows.map((row) => row.end - row.start), [24, 6, 1, 1, 1]);
    expect(managementTranscriptRows([]), isEmpty);
  });

  test('revealing catches up quickly and never splits a character', () {
    const text = 'ab😀😀😀 long enough to take a few steps to be revealed';
    var shown = 0;
    var steps = 0;
    while (shown < text.length) {
      shown = managementRevealStep(text, shown);
      final part = text.substring(0, shown);
      expect(part.runes.any((r) => r >= 0xD800 && r <= 0xDFFF), isFalse);
      steps++;
    }
    expect(steps, inInclusiveRange(3, 20));
    var large = 0;
    var count = 0;
    final long = 'x' * 20000;
    while (large < long.length) {
      large = managementRevealStep(long, large);
      count++;
    }
    expect(count, lessThan(50));
  });

  testWidgets('new text appears in steps, saved text at once', (tester) async {
    var shown = 0;
    Widget reveal(String text, int from) => Directionality(
      textDirection: TextDirection.ltr,
      child: ManagementTextReveal(
        key: ValueKey(from),
        text: text,
        shown: from,
        onShown: (value) => shown = value,
        builder: (_, visible, _) => Text(visible),
      ),
    );
    const text = 'The answer arrives in one piece.';
    await tester.pumpWidget(reveal(text, 0));
    expect(find.text(text), findsNothing);
    await tester.pump(const Duration(milliseconds: 100));
    expect(shown, inInclusiveRange(1, text.length - 1));
    for (var i = 0; i < 20; i++) {
      await tester.pump(const Duration(milliseconds: 100));
    }
    expect(find.text(text), findsOneWidget);
    expect(tester.binding.hasScheduledFrame, isFalse);
    await tester.pumpWidget(reveal(text, text.length));
    expect(find.text(text), findsOneWidget);
  });

  test('only reading upwards leaves the end', () {
    bool after(bool following, double delta, double extentAfter) =>
        managementFollowsAfterScroll(
          following: following,
          delta: delta,
          extentAfter: extentAfter,
        );
    expect(after(true, -30, 30), isFalse);
    expect(after(true, -2, 2), isTrue);
    expect(after(true, 10, 300), isTrue);
    expect(after(false, 10, 300), isFalse);
    expect(after(false, 10, 0), isTrue);
  });

  test('queue keeps order, its limit and paused messages', () {
    final queue = ManagementPromptQueue();
    for (var i = 0; i < 25; i++) {
      queue.add(ManagementDraftMessage('$i'));
    }
    expect(queue.items.length, ManagementPromptQueue.limit);
    queue.restore(const ManagementDraftMessage('back'));
    expect(queue.items.first.text, 'back');
    expect(queue.paused, isTrue);
    while (!queue.isEmpty) {
      queue.removeAt(0);
    }
    expect(queue.paused, isFalse);
    queue
      ..restore(const ManagementDraftMessage('again'))
      ..clear();
    expect((queue.isEmpty, queue.paused), (true, false));
  });
}
