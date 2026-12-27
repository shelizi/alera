import 'package:alera_web/src/features/workbench/domain/file_diff.dart';
import 'package:flutter_test/flutter_test.dart';

const _patch = '''
diff --git a/a.dart b/a.dart
index 1..2 100644
--- a/a.dart
+++ b/a.dart
@@ -1,4 +1,5 @@
 first
-final value = 1;
-gone
+final value = 2;
+  added
+more
 last
\\ No newline at end of file
@@ -10 +11 @@ void main() {
-  x;
+x;
''';

String _show(DiffRow row) => switch (row) {
  DiffDivider(:final text) || DiffNote(:final text) => text,
  DiffFileStart(:final path) => path,
  DiffPair(:final left, :final right) => [
    for (final line in [left, right])
      line == null
          ? '-'
          : '${line.oldNumber ?? ''}:${line.newNumber ?? ''} ${line.text}',
  ].join(' | '),
};

void main() {
  test('both versions stand beside each other with their line numbers', () {
    final diff = FileDiff.parse(_patch);
    expect(diff.sideBySide.map(_show), [
      '@@ -1,4 +1,5 @@',
      '1:1 first | 1:1 first',
      '2: final value = 1; | :2 final value = 2;',
      '3: gone | :3   added',
      '- | :4 more',
      '4:5 last | 4:5 last',
      '@@ -10 +11 @@ void main() {',
      '10:   x; | :11 x;',
    ]);
    expect((diff.added, diff.removed), (4, 3));
    expect(FileDiff.changesIn(diff.sideBySide), [2, 7]);
  });

  test('one column shows what was removed above what replaced it', () {
    final diff = FileDiff.parse(_patch);
    expect(diff.unified.skip(2).take(5).map(_show), [
      '2: final value = 1; | -',
      '3: gone | -',
      '- | :2 final value = 2;',
      '- | :3   added',
      '- | :4 more',
    ]);
    expect(FileDiff.changesIn(diff.unified), [2, 9]);
  });

  test('only the words that differ are marked', () {
    final (before, after) = FileDiff.changedParts(
      'final value = 1;',
      'final value = 22;',
    );
    expect(before, [(start: 14, end: 15)]);
    expect(after, [(start: 14, end: 16)]);
    expect(FileDiff.changedParts('one two', 'other line').$1, isEmpty);
  });

  test('ignored white space is no change', () {
    final diff = FileDiff.parse(_patch, whitespace: .ignoreAll);
    expect(_show(diff.sideBySide.last), '10:11   x; | 10:11 x;');
    expect(FileDiff.changesIn(diff.sideBySide), [2]);
    final kept = FileDiff.parse(_patch, whitespace: .ignoreEol);
    expect(FileDiff.changesIn(kept.sideBySide), [2, 7]);
  });

  test('a line that looks like a header is still a line', () {
    final diff = FileDiff.parse('@@ -1 +1 @@\n---- a\n+++ b\n');
    expect(diff.sideBySide.skip(1).map(_show), ['1: --- a | :1 ++ b']);
  });

  test('a binary file says so', () {
    final diff = FileDiff.parse(
      'diff --git a/x b/x\nBinary files a/x and b/x differ\n',
    );
    expect(diff.isEmpty, isTrue);
    expect(diff.notes, ['Binary files a/x and b/x differ']);
  });
}
