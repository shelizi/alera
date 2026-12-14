import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_layout_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_rows.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceFileDiff snapshot(String patch) => MobileWorkspaceFileDiff(
  relativePath: 'file.dart',
  patch: patch,
  truncated: false,
  area: 'unstaged',
);

void main() {
  test(
    'change block index preserves original boundaries with hidden context',
    () {
      final layouts = MobileGitPatchLayouts.forPatch(
        '@@ -1,3 +1,3 @@\n-a\n+b\n middle\n-c\n+d\n@@ -90 +90 @@\n-e\n+f',
      );
      for (final mode in MobileGitPatchMode.values) {
        for (final changesOnly in [false, true]) {
          final layout = layouts.layout(mode: mode, changesOnly: changesOnly);
          expect(
            layout.changeRows.map((index) => layout.rows[index].left?.text),
            ['-a', '-c', '-e'],
          );
          expect(() => layout.changeRows.clear(), throwsUnsupportedError);
        }
      }
    },
  );

  test(
    'same verified diff snapshot shares immutable parse and layouts on reopen',
    () {
      final diff = snapshot('@@ -1,3 +1,3 @@\n before\n-old\n+新 😀\n after\n');
      final first = MobileGitPatchLayouts.forPatch(diff.patch, snapshot: diff);
      final unified = first.layout(
        mode: MobileGitPatchMode.unified,
        changesOnly: false,
      );
      final split = first.layout(
        mode: MobileGitPatchMode.split,
        changesOnly: false,
      );
      final changes = first.layout(
        mode: MobileGitPatchMode.split,
        changesOnly: true,
      );
      final reopened = MobileGitPatchLayouts.forPatch(
        diff.patch,
        snapshot: diff,
      );
      expect(reopened, same(first));
      expect(reopened.lines, same(first.lines));
      expect(
        reopened.layout(mode: MobileGitPatchMode.unified, changesOnly: false),
        same(unified),
      );
      expect(
        reopened.layout(mode: MobileGitPatchMode.split, changesOnly: false),
        same(split),
      );
      expect(
        reopened.layout(mode: MobileGitPatchMode.split, changesOnly: true),
        same(changes),
      );
      expect(changes.rows.length, lessThan(split.rows.length));
      expect(split.maxChars, greaterThan(0));
      expect(() => first.lines.clear(), throwsUnsupportedError);
      expect(() => unified.rows.clear(), throwsUnsupportedError);
      // Different snapshot identities (even same filename/content) never
      // reuse derived layouts, and mismatched text cannot poison the key.
      final other = snapshot(diff.patch);
      expect(
        MobileGitPatchLayouts.forPatch(other.patch, snapshot: other),
        isNot(same(first)),
      );
      final mismatched = MobileGitPatchLayouts.forPatch(
        'other',
        snapshot: diff,
      );
      expect(mismatched, isNot(same(first)));
      expect(
        MobileGitPatchLayouts.forPatch(diff.patch, snapshot: diff),
        same(first),
      );
    },
  );

  test(
    'large diffs keep layout retention bounded and avoid weak-cache attachment',
    () {
      final diff = snapshot(
        '@@ -1,5000 +1,5000 @@\n${List.filled(5000, ' context\n').join()}',
      );
      final parsed = MobileGitPatchLayouts.forPatch(diff.patch, snapshot: diff);
      expect(
        MobileGitPatchLayouts.forPatch(diff.patch, snapshot: diff),
        isNot(same(parsed)),
      );
      final a = parsed.layout(
        mode: MobileGitPatchMode.unified,
        changesOnly: false,
      );
      final b = parsed.layout(
        mode: MobileGitPatchMode.split,
        changesOnly: false,
      );
      expect(a.rows.length, 5001);
      expect(b.rows.length, 5001);
      // More than the 8192 total row budget: older layout must be evicted.
      expect(
        parsed.layout(mode: MobileGitPatchMode.unified, changesOnly: false),
        isNot(same(a)),
      );
    },
  );
}
