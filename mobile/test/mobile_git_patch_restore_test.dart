import 'dart:io';

import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_lines.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_layout_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_rows.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_restore.dart';
import 'package:flutter_test/flutter_test.dart';

const path = 'src/a.dart';
const header =
    'diff --git a/$path b/$path\nindex abc1234..def5678 100644\n--- a/$path\n+++ b/$path\n';
MobileGitRestorePlan plan(
  String patch,
  String text, {
  String? selected,
  int block = 0,
}) {
  final visible = selected ?? patch;
  final layouts = MobileGitPatchLayouts.forPatch(visible);
  final layout = layouts.layout(
    mode: MobileGitPatchMode.unified,
    changesOnly: false,
  );
  final row = layout.rows[layout.changeRows[block]].left!;
  return prepareMobileGitRestore(
    relativePath: path,
    selectedPatch: visible,
    fullPatch: patch,
    workingText: text,
    anchor: row,
  );
}

void main() {
  test(
    'real Git index-to-worktree patch restores only the selected change',
    () async {
      final root = await Directory.systemTemp.createTemp(
        'alera-restore-fixture-',
      );
      try {
        Future<String> git(List<String> args) async {
          final result = await Process.run(
            'git',
            args,
            workingDirectory: root.path,
          );
          expect(result.exitCode, 0, reason: result.stderr.toString());
          return result.stdout as String;
        }

        await git(['init', '-q']);
        await git(['config', 'core.autocrlf', 'false']);
        final file = File('${root.path}/$path');
        await file.parent.create(recursive: true);
        await file.writeAsString('head\nold1\nmid\nold2');
        await git(['add', '--', path]);
        const working = 'head\nnew1\nmid\nnew2';
        await file.writeAsString(working);
        Future<String> patch(int context) => git([
          'diff',
          '--no-ext-diff',
          '--no-textconv',
          '--no-color',
          '--no-renames',
          '--unified=$context',
          '--',
          path,
        ]);
        final partial = await patch(0);
        final full = await patch(100000);
        final restored = plan(
          full,
          working,
          selected: partial,
          block: 1,
        ).restore();
        expect(restored.text, 'head\nnew1\nmid\nold2');
        expect(await file.readAsString(), working);
        expect(await git(['show', ':$path']), 'head\nold1\nmid\nold2');
      } finally {
        await root.delete(recursive: true);
      }
    },
  );
  test('restore one block keeps other edits, including CRLF and Unicode', () {
    const patch =
        '$header@@ -1,5 +1,5 @@\n head\r\n-old 🐱\r\n+new 🐶\r\n keep\r\n-old2\r\n+new2\r\n tail\r\n';
    const text = 'head\r\nnew 🐶\r\nkeep\r\nnew2\r\ntail\r\n';
    final result = plan(patch, text, block: 1).restore();
    expect(result.text, 'head\r\nnew 🐶\r\nkeep\r\nold2\r\ntail\r\n');
    expect(result.offset, 'head\r\nnew 🐶\r\nkeep\r\n'.length);
    expect(
      plan(patch, text).restore().text,
      'head\r\nold 🐱\r\nkeep\r\nnew2\r\ntail\r\n',
    );
  });
  test('partial patch matches exact coordinates in the complete patch', () {
    const full =
        '$header@@ -1,5 +1,5 @@\n head\n-old1\n+new1\n mid\n-old2\n+new2\n tail\n';
    const partial = '$header@@ -4 +4 @@\n-old2\n+new2\n';
    expect(
      plan(
        full,
        'head\nnew1\nmid\nnew2\ntail\n',
        selected: partial,
      ).restore().text,
      'head\nnew1\nmid\nold2\ntail\n',
    );
    expect(
      () => plan(
        full,
        'head\nnew1\nmid\nnew2\ntail\n',
        selected: partial.replaceAll('old2', 'unknown'),
      ),
      throwsFormatException,
    );
  });
  test(
    'pure additions, deletions, zero-count hunk and paired single lines',
    () {
      const add = '$header@@ -1 +1,3 @@\n first\n+one\n+two\n';
      expect(
        plan(add, 'first\none\ntwo\n').restore(lineIndex: 1).text,
        'first\none\n',
      );
      expect(plan(add, 'first\none\ntwo\n').restore().text, 'first\n');
      const deletion = '$header@@ -1,3 +1 @@\n first\n-one\n-two\n';
      expect(
        plan(deletion, 'first\n').restore(lineIndex: 1).text,
        'first\ntwo\n',
      );
      const empty = '$header@@ -1 +0,0 @@\n-original\n';
      expect(plan(empty, '').restore().text, 'original\n');
      const pair = '$header@@ -1,2 +1,2 @@\n-old1\n-old2\n+new1\n+new2\n';
      expect(
        plan(pair, 'new1\nnew2\n').restore(lineIndex: 1).text,
        'new1\nold2\n',
      );
    },
  );
  test('EOF marker stays in same block and exact newline is restored', () {
    const patch =
        '$header@@ -1 +1 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n';
    final layouts = MobileGitPatchLayouts.forPatch(patch);
    for (final mode in MobileGitPatchMode.values) {
      expect(
        layouts.layout(mode: mode, changesOnly: true).changeRows,
        hasLength(1),
      );
    }
    expect(plan(patch, 'new').restore().text, 'old');
    const newline =
        '$header@@ -1 +1 @@\n-old\n+new\n\\ No newline at end of file\n';
    expect(plan(newline, 'new').restore().text, 'old\n');
  });
  test('unequal mixed block requires whole restoration', () {
    const patch = '$header@@ -1 +1,2 @@\n-old\n+new1\n+new2\n';
    final prepared = plan(patch, 'new1\nnew2\n');
    expect(prepared.selectableLines, 0);
    expect(() => prepared.restore(lineIndex: 0), throwsFormatException);
    expect(prepared.restore().text, 'old\n');
  });
  test(
    'rejects filtered/malformed/partial/lossy or mismatched regular file patch',
    () {
      const patch = '$header@@ -1 +1 @@\n-old\n+new\n';
      for (final invalid in [
        patch.replaceAll('a/$path', 'a/other.dart'),
        patch.replaceAll('100644', '120000'),
        patch.replaceAll('old', '\ufffd'),
        patch.replaceAll('@@ -1 +1 @@', '@@ -1,2 +1 @@'),
        patch.replaceAll('@@ -1 +1 @@', '@@ -2 +2 @@'),
        '$patch$patch',
        patch.replaceAll(
          'index abc1234..def5678 100644',
          'old mode 100644\nnew mode 100755',
        ),
      ]) {
        expect(
          () => plan(invalid, 'new\n'),
          throwsFormatException,
          reason: invalid,
        );
      }
      expect(() => plan(patch, 'new\r\n'), throwsFormatException);
      expect(() => plan(patch, 'new\nextra\n'), throwsFormatException);
      expect(
        () => prepareMobileGitRestore(
          relativePath: path,
          selectedPatch: patch,
          fullPatch: patch,
          workingText: 'new\n',
          anchor: const MobileGitPatchLine(
            text: '+new',
            kind: MobileGitPatchLineKind.added,
            newLineNumber: 9,
          ),
        ),
        throwsFormatException,
      );
    },
  );
}
