import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_lines.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_rows.dart';
import 'package:test/test.dart';

void main() {
  test(
    'hunks retain distinct old and new line numbers and header-like source',
    () {
      final lines = classifyMobileGitPatchLines(
        '--- a/file\n+++ b/file\n@@ -10,3 +20,4 @@\n same\n--- old code\n+++ new code\n+extra\n tail\n\\ No newline at end of file\n@@ -50 +70 @@\n-a\n+b',
      );
      expect(lines[1].kind, MobileGitPatchLineKind.header);
      expect(lines[3].oldLineNumber, 10);
      expect(lines[3].newLineNumber, 20);
      expect(lines[4].kind, MobileGitPatchLineKind.removed);
      expect(lines[4].oldLineNumber, 11);
      expect(lines[5].kind, MobileGitPatchLineKind.added);
      expect(lines[5].newLineNumber, 21);
      expect(lines[7].oldLineNumber, 12);
      expect(lines[7].newLineNumber, 23);
      expect(lines[8].oldLineNumber, isNull);
      expect(lines[10].oldLineNumber, 50);
      expect(lines[11].newLineNumber, 70);
    },
  );

  test('split aligns uneven changes and keeps context numbers', () {
    final rows = buildMobileGitPatchRows(
      classifyMobileGitPatchLines(
        '@@ -1,3 +7,4 @@\n same\n-old\n+new\n+extra\n tail',
      ),
      mode: .split,
      changesOnly: false,
    );
    expect(rows, hasLength(5));
    expect(rows[0].spanning, isTrue);
    expect(rows[1].left, same(rows[1].right));
    expect(rows[1].left?.oldLineNumber, 1);
    expect(rows[1].right?.newLineNumber, 7);
    expect(rows[2].left?.text, '-old');
    expect(rows[2].right?.text, '+new');
    expect(rows[3].left, isNull);
    expect(rows[3].right?.text, '+extra');
    expect(rows[4].right?.newLineNumber, 10);
    final changed = buildMobileGitPatchRows(
      classifyMobileGitPatchLines('@@ -1,2 +1,2 @@\n context\n-old\n+new'),
      mode: .unified,
      changesOnly: true,
    );
    expect(changed.map((row) => row.left?.text), [
      '@@ -1,2 +1,2 @@',
      '-old',
      '+new',
    ]);
  });

  test('search is literal, case-insensitive, Unicode-safe and shared context is counted once', () {
    final rows = buildMobileGitPatchRows(
      classifyMobileGitPatchLines(
        '@@ -1,2 +1,2 @@\n 🐱 A.B a.b\n-old a.b\n+new A.B',
      ),
      mode: .split,
      changesOnly: false,
    );
    final search = searchMobileGitPatch(rows, 'a.b');
    expect(search.hits, hasLength(4));
    expect(search.hits.map((hit) => hit.side), [0, 0, 0, 1]);
    final emoji = searchMobileGitPatch(rows, '🐱').hits.single;
    expect(emoji.end - emoji.start, 2);
    expect(searchMobileGitPatch(rows, 'a.b', maxHits: 2).capped, isTrue);
    expect(searchMobileGitPatch(rows, 'a.b', maxHits: 4).capped, isFalse);
    expect(searchMobileGitPatch(rows, '').hits, isEmpty);
  });
}
