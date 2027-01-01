import 'dart:io';

import 'package:alera/src/features/agent_status/infra/grok_portable_home_resolver.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  test('configured nonportable Grok launcher wins over a portable PATH launcher', () {
    final root = Directory.systemTemp.createTempSync('alera-grok-home-');
    addTearDown(() => root.deleteSync(recursive: true));
    final home = root.path;
    final configured = File(p.join(root.path, 'configured', 'grok.exe'))
      ..parent.createSync(recursive: true)
      ..writeAsBytesSync(const <int>[]);
    final package = p.join(
      root.path,
      'path',
      'scoop',
      'apps',
      'grok_portable',
      'current',
    );
    final bin = Directory(p.join(package, 'bin'))..createSync(recursive: true);
    File(p.join(package, 'grok.exe')).writeAsBytesSync(const <int>[]);
    File(p.join(bin.path, 'grok.cmd')).writeAsStringSync(
      '@echo off\n'
      'setlocal\n'
      'call "%~dp0_grok-env.cmd"\n'
      '"%GROK_PORTABLE_ROOT%\\grok.exe" %*\n'
      'exit /b %ERRORLEVEL%\n',
    );
    File(p.join(bin.path, '_grok-env.cmd')).writeAsStringSync(
      '@echo off\n'
      'set "GROK_PORTABLE_ROOT=%~dp0.."\n'
      'for %%I in ("%GROK_PORTABLE_ROOT%") do set "GROK_PORTABLE_ROOT=%%~fI"\n'
      'set "USERPROFILE=%GROK_PORTABLE_ROOT%\\data\\home"\n'
      'set "HOME=%GROK_PORTABLE_ROOT%\\data\\home"\n'
      'set "APPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Roaming"\n'
      'set "LOCALAPPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Local"\n'
      'set "GROK_BIN_DIR=%GROK_PORTABLE_ROOT%"\n'
      'set "GROK_HOME=%USERPROFILE%\\.grok"\n',
    );
    final shims = Directory(p.join(root.path, 'shims'))..createSync();
    File(p.join(shims.path, 'grok.cmd'))
        .writeAsStringSync('@"${p.join(bin.path, 'grok.cmd')}" %*\n');

    final resolved = resolveGrokHome(
      homeDirectory: home,
      environment: <String, String>{
        'USERPROFILE': home,
        'PATH': shims.path,
        'PATHEXT': '.COM;.EXE;.BAT;.CMD',
      },
      windows: true,
      configuredExecutablePath: configured.path,
    );

    expect(resolved, p.join(home, '.grok'));
  }, skip: !Platform.isWindows);

  test('a package that runs the updated copy is still portable', () {
    final root = Directory.systemTemp.createTempSync('alera-grok-home-');
    addTearDown(() => root.deleteSync(recursive: true));
    final package = p.join(root.path, 'scoop', 'apps', 'grok_portable', '2');
    final bin = Directory(p.join(package, 'bin'))..createSync(recursive: true);
    File(p.join(package, 'grok.exe')).writeAsBytesSync(const <int>[]);
    final wrapper = File(p.join(bin.path, 'grok.cmd'))
      ..writeAsStringSync(
        '@echo off\n'
        'setlocal\n'
        'call "%~dp0_grok-env.cmd"\n'
        'set "GROK_EXE=%GROK_PORTABLE_ROOT%\\grok.exe"\n'
        'if exist "%USERPROFILE%\\.grok\\bin\\grok.exe" set "GROK_EXE=%USERPROFILE%\\.grok\\bin\\grok.exe"\n'
        '"%GROK_EXE%" %*\n'
        'exit /b %ERRORLEVEL%\n',
      );
    File(p.join(bin.path, '_grok-env.cmd')).writeAsStringSync(
      '@echo off\n'
      'set "GROK_PORTABLE_ROOT=%~dp0.."\n'
      'for %%I in ("%GROK_PORTABLE_ROOT%") do set "GROK_PORTABLE_ROOT=%%~fI"\n'
      'set "USERPROFILE=%GROK_PORTABLE_ROOT%\\data\\home"\n'
      'set "HOME=%GROK_PORTABLE_ROOT%\\data\\home"\n'
      'set "APPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Roaming"\n'
      'set "LOCALAPPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Local"\n'
      'set "GROK_BIN_DIR=%GROK_PORTABLE_ROOT%"\n'
      'set "GROK_HOME=%USERPROFILE%\\.grok"\n',
    );

    final resolved = resolveGrokHome(
      homeDirectory: root.path,
      environment: <String, String>{'USERPROFILE': root.path},
      windows: true,
      configuredExecutablePath: wrapper.path,
    );

    expect(resolved, endsWith(p.join('data', 'home', '.grok')));
  }, skip: !Platform.isWindows);
}
