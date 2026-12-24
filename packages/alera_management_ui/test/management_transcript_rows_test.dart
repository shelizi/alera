import 'package:alera_management/alera_management.dart';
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

void main() {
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
      'turn 1-4',
      'message 4-5',
      'message 5-6',
    ]);
    expect(closed[1].elapsed, const Duration(seconds: 32));
    final open = managementTranscriptRows(messages, openTurns: {'turn-g:7'});
    expect(shape(open), [
      'message 0-1',
      'turn 1-4',
      'message 1-2',
      'tools 2-4',
      'message 4-5',
      'message 5-6',
    ]);
    expect({for (final row in open) row.key}.length, open.length);
  });

  test('running, failed and answerless turns hide nothing', () {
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
      ['message 0-1', 'tools 1-2', 'message 2-3', 'message 3-4'],
    );
    expect(
      shape(
        managementTranscriptRows([
          said('user', 'g:1'),
          tool('g:2'),
          ended('g:3', 'end_turn'),
        ]),
      ),
      ['message 0-1', 'tools 1-2'],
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
    await tester.pump(const Duration(milliseconds: 50));
    expect(shown, inInclusiveRange(1, text.length - 1));
    for (var i = 0; i < 20; i++) {
      await tester.pump(const Duration(milliseconds: 50));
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
  });
}
