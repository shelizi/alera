import 'package:alera/src/features/workbench/domain/terminal_tab_title.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a program path is shown by its file name', () {
    expect(
      shownTerminalTitle(r'C:\Program Files\Alera\alera.exe'),
      'alera.exe',
    );
    expect(shownTerminalTitle(r'\\host\tools\Agent.CMD'), 'Agent.CMD');
  });

  test('other titles stay as they are', () {
    for (final title in [
      'Fix the login',
      r'C:\work\alera',
      r'C:\WINDOWS\system32\cmd.exe - ping localhost',
      'Read tool/build.exe',
      '/home/user/project',
    ]) {
      expect(shownTerminalTitle(title), title);
    }
  });
}
