import 'dart:convert';
import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:flutter_test/flutter_test.dart';

/// The data both desktop apps have to agree on.
List<Map<String, dynamic>> _fixture(String name) => (jsonDecode(
  File('../alera_management/test/fixtures/editor_assist/$name.json')
      .readAsStringSync(),
) as List).cast<Map<String, dynamic>>();

void main() {
  test('reads a change out of a reply', () {
    for (final one in _fixture('reply_parsing')) {
      final parsed = managementEditReply(one['reply'] as String);
      expect(parsed.editId, one['editId'], reason: '${one['name']}');
      expect(parsed.proposal, one['proposal'], reason: '${one['name']}');
      if (one['answer'] case final answer?) {
        expect(parsed.answer, answer, reason: '${one['name']}');
      }
    }
  });

  test('keeps the line breaks of the file', () {
    for (final one in _fixture('replacement')) {
      expect(
        managementEditInsertion(
          one['text'] as String,
          one['start'] as int,
          one['end'] as int,
          one['proposal'] as String,
        ),
        one['inserted'],
        reason: '${one['name']}',
      );
    }
  });

  test('keys unsaved text of the group chat by its one recipient', () {
    for (final one in _fixture('sent_once_keys')) {
      if (one['room'] != true) continue;
      expect(
        managementRoomSentKey(
          (one['recipients'] as List).cast<String>(),
          starts: one['startsWorker'] as bool,
        ),
        one['key'],
        reason: '${one['name']}',
      );
    }
  });

  test('splits a proposal into changes of the file', () {
    for (final one in _fixture('hunks')) {
      final text = one['text'] as String;
      final result = managementEditResult(
        text,
        one['start'] as int,
        one['end'] as int,
        ManagementEditProposal.from(one['proposal'])!,
      );
      expect(result, one['result'], reason: '${one['name']}');
      if (result == null) continue;
      expect(
        [
          for (final hunk in managementEditHunks(text, result))
            {'line': hunk.line, 'removed': hunk.removed, 'added': hunk.added},
        ],
        one['hunks'],
        reason: '${one['name']}',
      );
    }
  });

  test('places changes only where it is certain', () {
    for (final one in _fixture('places')) {
      final review = ManagementEditReview.of(
        one['base'] as String,
        0,
        0,
        ManagementEditProposal.from(one['proposal'])!,
      )!;
      final current = one['current'] as String;
      expect(review.places(current), one['places'], reason: '${one['name']}');
      expect(
        review.acceptAll(current),
        one['accepted'],
        reason: '${one['name']}',
      );
    }
  });

  test('accepts one change and still places the others', () {
    const text = 'a\nb\nc\nd\ne\nf\ng\nh\n';
    final review = ManagementEditReview(
      text,
      managementEditHunks(text, 'a\nB\nB2\nc\nd\ne\nf\nG\nh\n'),
    );
    final first = review.accept(text, 0)!;
    expect(first.text, 'a\nB\nB2\nc\nd\ne\nf\ng\nh\n');
    expect(first.rest.acceptAll(first.text), 'a\nB\nB2\nc\nd\ne\nf\nG\nh\n');
    // Text written where a change belongs is never overwritten.
    expect(review.acceptAll(text.replaceFirst('g', 'x')), isNull);
    expect(review.discard(1).acceptAll(text), first.text);
  });

  test('replaces only what differs, never half a character', () {
    final splice = managementEditSplice('a\u{1F600}b', 'a\u{1F601}b');
    expect((splice.start, splice.end, splice.inserted), (1, 3, '\u{1F601}'));
  });
}
