import 'package:alera_web/src/features/workbench/domain/typed_path.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a pasted path loses its quotes and gives its line', () {
    final typed = TypedPath.parse(r' "C:\work\app\lib\main.dart:12:4" ')!;
    expect((typed.path, typed.line), ('C:/work/app/lib/main.dart', 12));
    expect(typed.isWhole, isTrue);
    expect(TypedPath.parse('  '), isNull);
    expect(TypedPath.parse('lib/main.dart')!.isWhole, isFalse);
  });

  test('a path is found inside its workspace only', () {
    final typed = TypedPath.parse(r'c:\Work\App\lib\Main.dart')!;
    expect(typed.within(r'C:\work\app'), 'lib/Main.dart');
    expect(typed.within(r'\\?\C:\work\app'), 'lib/Main.dart');
    expect(typed.within(r'C:\work\ap'), isNull);
    expect(TypedPath.parse('/srv/App/a')!.within('/srv/app'), isNull);
    expect(TypedPath.parse('/srv/app/../b/a')!.within('/srv/app'), isNull);
    expect(TypedPath.parse('/srv/app/../b/a')!.within('/srv/b'), 'a');
  });
}
