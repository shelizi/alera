import 'package:alera/src/features/workbench/domain/git_merge_conflict_document.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('parseGitMergeConflictDocument', () {
    test('parses standard two-way conflicts and resolves per hunk', () {
      const input =
          'header\n'
          '<<<<<<< HEAD\n'
          'ours 1\n'
          '=======\n'
          'theirs 1\n'
          '>>>>>>> feature\n'
          'middle\n'
          '<<<<<<< HEAD\n'
          'ours 2\n'
          '=======\n'
          'theirs 2\n'
          '>>>>>>> feature\n'
          'footer\n';

      final parsed = parseGitMergeConflictDocument(input);
      expect(parsed.hasUnparseableMarkers, isFalse);
      expect(parsed.hunkCount, 2);
      expect(parsed.resolvedCount, 0);
      expect(parsed.allResolved, isFalse);
      expect(parsed.buildMergedText(), isNull);

      final step1 = parsed.resolveHunk(0, MergeHunkChoice.current);
      expect(step1.resolvedCount, 1);
      expect(step1.allResolved, isFalse);
      expect(step1.buildDraftText(), contains('ours 1\nmiddle\n<<<<<<< HEAD'));

      final step2 = step1.resolveHunk(1, MergeHunkChoice.bothCurrentFirst);
      expect(step2.allResolved, isTrue);
      expect(
        step2.buildMergedText(),
        'header\nours 1\nmiddle\nours 2\ntheirs 2\nfooter\n',
      );
    });

    test('parses diff3 conflict blocks with base and preserves CRLF', () {
      const input =
          'line1\r\n'
          '<<<<<<< HEAD\r\n'
          'ours\r\n'
          '||||||| base\r\n'
          'ancestor\r\n'
          '=======\r\n'
          'theirs\r\n'
          '>>>>>>> feature\r\n'
          'line2\r\n';

      final parsed = parseGitMergeConflictDocument(input);
      expect(parsed.hasUnparseableMarkers, isFalse);
      expect(parsed.hunkCount, 1);
      final hunk = parsed.hunks.single;
      expect(hunk.oursLabel, 'HEAD');
      expect(hunk.baseLabel, 'base');
      expect(hunk.base, 'ancestor\r\n');
      expect(hunk.theirsLabel, 'feature');

      expect(
        parsed.resolveHunk(0, MergeHunkChoice.base).buildMergedText(),
        'line1\r\nancestor\r\nline2\r\n',
      );
      expect(
        parsed.resolveHunk(0, MergeHunkChoice.bothIncomingFirst).buildMergedText(),
        'line1\r\ntheirs\r\nours\r\nline2\r\n',
      );
      expect(parsed.buildDraftText(), input);
    });

    test('resolveAll skips base choice when a hunk has no base stage', () {
      const input =
          '<<<<<<< HEAD\n'
          'a\n'
          '=======\n'
          'b\n'
          '>>>>>>> feature\n';

      final parsed = parseGitMergeConflictDocument(input);
      final unchanged = parsed.resolveAll(MergeHunkChoice.base);
      expect(unchanged.resolvedCount, 0);

      final incoming = parsed.resolveAll(MergeHunkChoice.incoming);
      expect(incoming.allResolved, isTrue);
      expect(incoming.buildMergedText(), 'b\n');
    });

    test('flags nested or unbalanced markers as unparseable', () {
      const nested =
          '<<<<<<< HEAD\n'
          '<<<<<<< inner\n'
          'a\n'
          '=======\n'
          'b\n'
          '>>>>>>> feature\n';
      expect(parseGitMergeConflictDocument(nested).hasUnparseableMarkers, isTrue);

      const stray = 'hello\n=======\nworld\n';
      expect(parseGitMergeConflictDocument(stray).hasUnparseableMarkers, isTrue);

      const unclosed = '<<<<<<< HEAD\nours\n=======\ntheirs\n';
      expect(parseGitMergeConflictDocument(unclosed).hasUnparseableMarkers, isTrue);
    });

    test('does not flag plain text or markdown dividers without markers', () {
      const text = 'hello\n========\nworld\n';
      expect(hasGitConflictMarkers(text), isFalse);
      final parsed = parseGitMergeConflictDocument(text);
      expect(parsed.hasUnparseableMarkers, isFalse);
      expect(parsed.hasHunks, isFalse);
      expect(parsed.buildMergedText(), text);
    });

    test('detects conflict markers including diff3 base marker', () {
      expect(hasGitConflictMarkers('<<<<<<< HEAD\n'), isTrue);
      expect(hasGitConflictMarkers('||||||| base\n'), isTrue);
      expect(hasGitConflictMarkers('=======\n'), isTrue);
      expect(hasGitConflictMarkers('>>>>>>> topic\n'), isTrue);
      expect(hasGitConflictMarkers('normal line\n'), isFalse);
    });
  });

  test('keeps the text when markers nest or repeat', () {
    for (final text in <String>[
      '<<<<<<< a\nx\n<<<<<<< b\n',
      '<<<<<<< a\nx\n||||||| b\ny\n||||||| b\n',
      '<<<<<<< a\nx\n=======\ny\n=======\n',
      '<<<<<<< a\nx\n>>>>>>> b\n',
    ]) {
      final parsed = parseGitMergeConflictDocument(text);
      expect(parsed.hasUnparseableMarkers, isTrue, reason: text);
      expect(parsed.originalText, text);
      expect(
        parsed.segments.single,
        isA<GitMergeTextSegment>().having((it) => it.text, 'text', text),
      );
    }
  });

  test('joins sides without a final line ending and clears a choice', () {
    const hunk = GitMergeConflictHunk(
      index: 0,
      oursLabel: 'a',
      ours: 'one',
      theirsLabel: 'b',
      theirs: 'two\r\n',
      choice: MergeHunkChoice.bothCurrentFirst,
    );
    expect(hunk.resolvedText, 'one\r\ntwo\r\n');
    expect(hunk.copyWith().resolvedText, hunk.resolvedText);
    expect(hunk.copyWith(clearChoice: true).resolvedText, isNull);
    expect(
      hunk.copyWith(choice: MergeHunkChoice.incoming).resolvedText,
      'two\r\n',
    );
  });

  test('keeps a last line without a line ending', () {
    final parsed = parseGitMergeConflictDocument('one\nlast');
    expect(parsed.buildMergedText(), 'one\nlast');
  });
}
