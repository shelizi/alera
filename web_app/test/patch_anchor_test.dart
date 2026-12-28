import 'package:alera_web/src/features/workbench/domain/patch_anchor.dart';
import 'package:flutter_test/flutter_test.dart';

const _patch = '''
diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -1,4 +1,4 @@
 one
-two
-three
+Two
+Three
 four
@@ -10,2 +10,4 @@
 ten
+new
+-- dashes
+++ pluses
 eleven
@@ -20,2 +22,3 @@
-old
+first
+second
 end
''';

void main() {
  test('a line is found by its number in either version', () {
    final added = PatchAnchor.find(_patch, old: false, number: 3)!;
    expect((added.text, added.index, added.splits), ('+Three', 1, true));
    final removed = PatchAnchor.find(_patch, old: true, number: 2)!;
    expect((removed.text, removed.index), ('-two', 0));
  });

  test('added lines that look like a file header are still lines', () {
    final line = PatchAnchor.find(_patch, old: false, number: 13)!;
    expect((line.text, line.index, line.splits), ('+++ pluses', 2, true));
  });

  test('a change with another number of lines cannot be split', () {
    expect(PatchAnchor.find(_patch, old: false, number: 23)!.splits, isFalse);
  });

  test('lines that did not change are not found', () {
    expect(PatchAnchor.find(_patch, old: false, number: 1), isNull);
    expect(PatchAnchor.find(_patch, old: false, number: 99), isNull);
  });
}
