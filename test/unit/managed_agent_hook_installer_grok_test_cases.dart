part of 'managed_agent_hook_installer_test.dart';

void _registerGrokHookInstallerTests(
  Directory Function() readHome,
  ManagedAgentHookInstallService Function() readService,
) {
  test('installs and removes dedicated Grok Build hooks', () {
    final home = readHome();
    final service = readService();
    final configPath = p.join(home.path, '.grok', 'hooks', 'alera-status.json');
    _writeJson(configPath, <String, Object?>{
      'hooks': <String, Object?>{
        'UserPromptSubmit': <Object?>[
          <String, Object?>{
            'hooks': <Object?>[
              <String, Object?>{'type': 'command', 'command': 'echo user-hook'},
            ],
          },
        ],
      },
    });

    final installed = service.install(.grok);
    final hooks = _hooks(configPath);

    expect(installed.state, ManagedAgentHookInstallState.installed);
    expect(
      hooks.keys,
      containsAll(<String>[
        'SessionStart',
        'UserPromptSubmit',
        'PreToolUse',
        'PostToolUse',
        'PostToolUseFailure',
        'Notification',
        'SubagentStart',
        'SubagentStop',
        'Stop',
        'StopFailure',
        'StopCancelled',
        'SessionEnd',
      ]),
    );
    expect(_commandsFor(hooks, 'UserPromptSubmit'), contains('echo user-hook'));
    expect(_managedCommandCount(hooks, 'alera-grok-hook.sh'), 12);
    expect(
      File(p.join(home.path, '.alera', 'agent-hooks', 'alera-grok-hook.sh'))
          .readAsStringSync(),
      contains('/hook/grok'),
    );

    final removed = service.remove(.grok);
    expect(removed.state, ManagedAgentHookInstallState.notInstalled);
    expect(_commandsFor(_hooks(configPath), 'UserPromptSubmit'), <String>[
      'echo user-hook',
    ]);
  });

  test('uses a Windows-safe command for Grok Build hooks', () {
    final home = readHome();
    final windowsHome = p.join(home.path, 'Home With Spaces');
    final windowsService = ManagedAgentHookInstallService(
      homeDirectory: windowsHome,
      platform: .windows,
      environment: <String, String>{'USERPROFILE': home.path},
    );

    final installed = windowsService.install(.grok);
    final hooks = _hooks(installed.configPath);

    expect(installed.state, ManagedAgentHookInstallState.installed);
    final command = _commandsFor(hooks, 'SessionStart').single;
    expect(command, startsWith('cmd /d /s /c'));
    expect(command, contains('ALERA_GROK_EVENT'));
    expect(command, isNot(contains("MSYS2_ARG_CONV_EXCL='*'")));
    final script = File(
      p.join(windowsHome, '.alera', 'agent-hooks', 'alera-grok-hook.cmd'),
    ).readAsStringSync();
    expect(
      script,
      contains(
        r'if ([string]::IsNullOrWhiteSpace($inputData)) { if ($completion) { $payload=@{} } else { exit 0 } }',
      ),
    );
    expect(script, contains(r'Start-Sleep -Milliseconds (50 * $attempt)'));
  });

  test('installs Grok Build hooks under GROK_HOME', () {
    final home = readHome();
    final grokHome = p.join(home.path, 'custom-grok-home');
    final customService = ManagedAgentHookInstallService(
      homeDirectory: home.path,
      platform: .posix,
      environment: <String, String>{'HOME': home.path, 'GROK_HOME': grokHome},
    );

    final installed = customService.install(.grok);

    expect(
      installed.configPath,
      p.join(grokHome, 'hooks', 'alera-status.json'),
    );
    expect(installed.state, ManagedAgentHookInstallState.installed);
  });

  test('installs Grok hooks for configured and PATH Scoop portable homes', () {
    final root = Directory.systemTemp.createTempSync('alera-grok-portable-');
    addTearDown(() => root.deleteSync(recursive: true));
    String portablePackage(String name) {
      final package = p.join(
        root.path,
        name,
        'scoop',
        'apps',
        'grok_portable',
        'current',
      );
      final bin = Directory(p.join(package, 'bin'))
        ..createSync(recursive: true);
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
      return package;
    }

    final configuredPackage = portablePackage('configured');
    final pathPackage = portablePackage('path');
    final shimDirectory = Directory(p.join(root.path, 'shims'))..createSync();
    File(p.join(shimDirectory.path, 'grok.cmd'))
        .writeAsStringSync('@"${p.join(pathPackage, 'bin', 'grok.cmd')}" %*\n');
    final service = ManagedAgentHookInstallService(
      homeDirectory: root.path,
      platform: .windows,
      environment: <String, String>{
        'USERPROFILE': root.path,
        'PATH': shimDirectory.path,
        'PATHEXT': '.COM;.EXE;.BAT;.CMD',
      },
      grokExecutablePath: p.join(configuredPackage, 'bin', 'grok.cmd'),
    );

    final installed = service.install(.grok);
    final configuredHooks = _hooks(
      p.join(
        configuredPackage,
        'data',
        'home',
        '.grok',
        'hooks',
        'alera-status.json',
      ),
    );
    final pathHooks = _hooks(
      p.join(
        pathPackage,
        'data',
        'home',
        '.grok',
        'hooks',
        'alera-status.json',
      ),
    );

    expect(installed.state, ManagedAgentHookInstallState.installed);
    for (final hooks in <Map<String, Object?>>[configuredHooks, pathHooks]) {
      expect(_commandsFor(hooks, 'SubagentStart'), hasLength(1));
      expect(_commandsFor(hooks, 'SubagentStop'), hasLength(1));
    }
  }, skip: !Platform.isWindows);
}
