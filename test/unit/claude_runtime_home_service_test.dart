import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/agent_status/infra/claude_runtime_home_service.dart';
import 'package:alera/src/features/agent_status/infra/managed_agent_hook_installer.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

part 'claude_runtime_home_service_test_harness.dart';
part 'claude_runtime_home_service_ccs_test_cases.dart';

void main() {
  group('ClaudeRuntimeHomeService', () {
    late Directory root;
    late Directory home;
    late Directory support;
    late ClaudeRuntimeHomeService service;

    setUp(() async {
      root = await Directory.systemTemp.createTemp('alera-claude-runtime-');
      home = Directory(p.join(root.path, 'home'))..createSync(recursive: true);
      support = Directory(p.join(root.path, 'support'))
        ..createSync(recursive: true);
      service = ClaudeRuntimeHomeService(
        homeDirectory: home.path,
        applicationSupportDirectory: () async => support,
        platform: .posix,
        environment: <String, String>{'HOME': home.path},
        syncMacOSKeychainCredentials: false,
      );
    });

    tearDown(() {
      if (root.existsSync()) {
        root.deleteSync(recursive: true);
      }
    });

    _registerClaudeRuntimeCcsTests(() => home, () => support, () => service);
    test(
      'terminal launch skips mirroring the full Claude resource tree',
      () async {
        final sourceProjects = Directory(
          p.join(home.path, '.claude', 'projects'),
        )..createSync(recursive: true);
        File(p.join(sourceProjects.path, 'session.jsonl'))
            .writeAsStringSync('source session remains untouched');
        var copied = 0;
        var fingerprinted = 0;
        final launchService = ClaudeRuntimeHomeService(
          homeDirectory: home.path,
          applicationSupportDirectory: () async => support,
          platform: .posix,
          environment: <String, String>{'HOME': home.path},
          syncMacOSKeychainCredentials: false,
          resourceLinkCreator: ({required sourcePath, required targetPath}) =>
              throw const FileSystemException('symlinks disabled'),
          resourceCopier: ({required sourcePath, required targetPath}) async {
            copied++;
          },
          resourceFingerprinter: (sourcePath) async {
            fingerprinted++;
            return 'sha256:test';
          },
        );

        final first = await launchService.prepareForTerminalLaunch();
        final second = await launchService.prepareForTerminalLaunch();

        expect(first.hookStatus.state, ManagedAgentHookInstallState.installed);
        expect(second.codeCopySettingsPath, isNotNull);
        expect(copied, 0);
        expect(fingerprinted, 0);
        expect(
          FileSystemEntity.typeSync(
            p.join(first.runtimeHomePath, 'projects'),
            followLinks: false,
          ),
          FileSystemEntityType.notFound,
        );
        expect(
          File(p.join(sourceProjects.path, 'session.jsonl')).existsSync(),
          isTrue,
        );
      },
    );

    test('prepares a runtime config without mutating user settings', () async {
      final sourceSettingsPath = p.join(home.path, '.claude', 'settings.json');
      _writeJson(sourceSettingsPath, <String, Object?>{
        'apiKeyHelper': 'echo api-key',
        'env': <String, Object?>{'FOO': 'bar'},
        'hooks': <String, Object?>{
          'UserPromptSubmit': <Object?>[_userHook('echo user-hook')],
        },
      });
      final sourcePluginFile =
          File(p.join(home.path, '.claude', 'plugins', 'demo.md'))
            ..createSync(recursive: true)
            ..writeAsStringSync('plugin contents');
      final legacyConfig = File(p.join(home.path, '.claude.json'))
        ..writeAsStringSync('{"projects":{}}\n');

      await service.install();
      final preparation = await service.prepareForTerminalLaunch();

      // --settings must contain *only* our Hook commands. The normal runtime
      // settings includes personal CLI preferences and arbitrary user Hooks,
      // which must not be duplicated by an additional settings file.
      final isolatedCopySettings = preparation.codeCopySettingsPath;
      expect(isolatedCopySettings, isNotNull);
      final isolatedConfig = _readJson(isolatedCopySettings!);
      expect(isolatedConfig.keys, <String>['hooks']);
      final isolatedHooks = _hooks(isolatedCopySettings);
      expect(_managedCommandCount(isolatedHooks, 'alera-claude-hook.sh'), 3);
      expect(isolatedHooks.keys.toSet(), <String>{
        'SessionStart',
        'MessageDisplay',
        'Stop',
      });
      expect(_commandsFor(isolatedHooks, 'UserPromptSubmit'), isEmpty);

      final expectedRuntimeHome = p.join(
        support.path,
        'agent-runtime-homes',
        'claude',
        'home',
      );
      expect(preparation.runtimeHomePath, expectedRuntimeHome);
      expect(preparation.environment, isEmpty);
      expect(
        preparation.hookStatus.state,
        ManagedAgentHookInstallState.installed,
      );

      final sourceSettings = _readJson(sourceSettingsPath);
      expect(sourceSettings['apiKeyHelper'], 'echo api-key');
      // User Claude settings are leftover-stripped only. Grok scans this
      // file, so install must not write Alera commands here.
      expect(
        _managedCommandCount(
          _hooks(sourceSettingsPath),
          'alera-claude-hook.sh',
        ),
        0,
      );
      expect(
        _commandsFor(_hooks(sourceSettingsPath), 'UserPromptSubmit'),
        contains('echo user-hook'),
      );

      final runtimeSettingsPath = p.join(
        preparation.runtimeHomePath,
        'settings.json',
      );
      final runtimeSettings = _readJson(runtimeSettingsPath);
      expect(runtimeSettings['apiKeyHelper'], 'echo api-key');
      expect(runtimeSettings['env'], <String, Object?>{'FOO': 'bar'});
      final runtimeHooks = _hooks(runtimeSettingsPath);
      expect(
        _commandsFor(runtimeHooks, 'UserPromptSubmit'),
        contains('echo user-hook'),
      );
      expect(_managedCommandCount(runtimeHooks, 'alera-claude-hook.sh'), 9);
      final hookScriptFile = File(
        p.join(home.path, '.alera', 'agent-hooks', 'alera-claude-hook.sh'),
      );
      expect(hookScriptFile.existsSync(), isTrue);
      final hookScript = hookScriptFile.readAsStringSync();
      expect(hookScript, contains('sleep 0.05'));
      expect(hookScript, contains('sleep 0.10'));

      final runtimePluginFile = File(
        p.join(preparation.runtimeHomePath, 'plugins', 'demo.md'),
      );
      expect(
        runtimePluginFile.readAsStringSync(),
        sourcePluginFile.readAsStringSync(),
      );
      final runtimeLegacyConfig = File(
        p.join(preparation.runtimeHomePath, '.claude.json'),
      );
      expect(
        runtimeLegacyConfig.readAsStringSync(),
        legacyConfig.readAsStringSync(),
      );
    });

    test(
      'uses inherited CLAUDE_CONFIG_DIR as the source config directory',
      () async {
        final customConfig = Directory(p.join(root.path, 'custom-claude'))
          ..createSync(recursive: true);
        _writeJson(
          p.join(customConfig.path, 'settings.json'),
          <String, Object?>{'theme': 'dark'},
        );
        File(p.join(home.path, '.claude.json')).writeAsStringSync('{}\n');
        final customService = ClaudeRuntimeHomeService(
          homeDirectory: home.path,
          applicationSupportDirectory: () async => support,
          platform: .posix,
          environment: <String, String>{
            'HOME': home.path,
            'CLAUDE_CONFIG_DIR': customConfig.path,
          },
          syncMacOSKeychainCredentials: false,
        );

        final preparation = await customService.prepareForTerminalLaunch();

        final runtimeSettings = _readJson(
          p.join(preparation.runtimeHomePath, 'settings.json'),
        );
        expect(runtimeSettings['theme'], 'dark');
        expect(
          File(p.join(preparation.runtimeHomePath, '.claude.json'))
              .existsSync(),
          isFalse,
        );
      },
    );

    test('reports not installed before runtime hooks exist', () async {
      final status = await service.status();

      expect(status.state, ManagedAgentHookInstallState.notInstalled);
      expect(status.managedHooksPresent, isFalse);
      expect(
        status.configPath,
        p.join(
          support.path,
          'agent-runtime-homes',
          'claude',
          'home',
          'settings.json',
        ),
      );
    });

    test('reports invalid runtime settings as an error', () async {
      final runtimeSettingsPath = p.join(
        support.path,
        'agent-runtime-homes',
        'claude',
        'home',
        'settings.json',
      );
      File(runtimeSettingsPath)
        ..createSync(recursive: true)
        ..writeAsStringSync('{not json');

      final status = await service.status();
      final removeStatus = await service.remove();

      expect(status.state, ManagedAgentHookInstallState.error);
      expect(removeStatus.state, ManagedAgentHookInstallState.error);
      expect(status.configPath, runtimeSettingsPath);
      expect(removeStatus.configPath, runtimeSettingsPath);
    });

    test('reports partial status when a managed event is missing', () async {
      final preparation = await service.prepareForTerminalLaunch();
      final runtimeSettingsPath = p.join(
        preparation.runtimeHomePath,
        'settings.json',
      );
      final runtimeConfig = _readJson(runtimeSettingsPath);
      final runtimeHooks = Map<String, Object?>.from(
        runtimeConfig['hooks'] as Map,
      );
      runtimeHooks.remove('Stop');
      runtimeConfig['hooks'] = runtimeHooks;
      _writeJson(runtimeSettingsPath, runtimeConfig);

      final status = await service.status();

      expect(status.state, ManagedAgentHookInstallState.partial);
      expect(status.managedHooksPresent, isTrue);
      expect(status.detail, contains('Managed hook missing for events: Stop.'));
    });

    test('uses cmd runtime hooks on Windows', () async {
      final windowsService = ClaudeRuntimeHomeService(
        homeDirectory: home.path,
        applicationSupportDirectory: () async => support,
        platform: .windows,
        environment: <String, String>{'USERPROFILE': home.path},
        syncMacOSKeychainCredentials: false,
      );

      final preparation = await windowsService.prepareForTerminalLaunch();

      final runtimeHooks = _hooks(
        p.join(preparation.runtimeHomePath, 'settings.json'),
      );
      expect(_managedCommandCount(runtimeHooks, 'alera-claude-hook.cmd'), 9);
      final promptCommand = _commandsFor(
        runtimeHooks,
        'UserPromptSubmit',
      ).single;
      expect(promptCommand, contains("MSYS2_ARG_CONV_EXCL='*'"));
      expect(promptCommand, contains('cmd.exe /d /s /c call '));
      expect(promptCommand, isNot(contains('/c \'if exist "')));
      expect(promptCommand, isNot(startsWith('cmd /d /s /c')));
      final hookScript = File(
        p.join(home.path, '.alera', 'agent-hooks', 'alera-claude-hook.cmd'),
      ).readAsStringSync();
      expect(hookScript, contains('/hook/claude'));
      expect(
        hookScript,
        contains(r'Start-Sleep -Milliseconds (50 * $attempt)'),
      );
    });

    test(
      'actual Windows Claude managed Hook script sends prompt and Stop events',
      () async {
        // Execute only the generated private hook script, not Claude itself,
        // using a disposable home and local HTTP sink. No user config or
        // credential is read or modified.
        final isolatedHome = Directory(
          p.join(root.path, 'Windows Hook Home With Spaces'),
        )..createSync(recursive: true);
        final windowsService = ClaudeRuntimeHomeService(
          homeDirectory: isolatedHome.path,
          applicationSupportDirectory: () async => support,
          platform: .windows,
          environment: <String, String>{'USERPROFILE': isolatedHome.path},
          syncMacOSKeychainCredentials: false,
        );
        final preparation = await windowsService.prepareForTerminalLaunch();
        expect(
          preparation.hookStatus.state,
          ManagedAgentHookInstallState.installed,
        );
        final scriptPath = p.join(
          isolatedHome.path,
          '.alera',
          'agent-hooks',
          'alera-claude-hook.cmd',
        );
        expect(File(scriptPath).existsSync(), isTrue);

        final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
        addTearDown(() => server.close(force: true));
        final events = <Map<String, Object?>>[];
        final observed = Completer<void>();
        server.listen((request) async {
          final rawBody = await utf8.decoder.bind(request).join();
          final payload = Map<String, Object?>.from(jsonDecode(rawBody) as Map);
          events.add(<String, Object?>{
            'method': request.method,
            'path': request.uri.path,
            'tokenValid':
                request.headers.value('X-Alera-Agent-Hook-Token') ==
                'test-only-hook-token',
            'body': payload,
          });
          request.response.statusCode = HttpStatus.noContent;
          await request.response.close();
          if (events.length == 2 && !observed.isCompleted) {
            observed.complete();
          }
        });

        for (final eventName in <String>['UserPromptSubmit', 'Stop']) {
          final child = await Process.start(
            'cmd.exe',
            <String>['/d', '/c', 'call', scriptPath],
            workingDirectory: isolatedHome.path,
            environment: <String, String>{
              'ALERA_AGENT_HOOK_PORT': server.port.toString(),
              'ALERA_AGENT_HOOK_TOKEN': 'test-only-hook-token',
              'ALERA_TERMINAL_SESSION_ID': 'private-session',
              'ALERA_WORKSPACE_ID': 'private-workspace',
              'ALERA_TAB_ID': 'private-tab',
              'ALERA_AGENT_HOOK_EVENT': eventName,
              'ALERA_AGENT_HOOK_VERSION': '1',
              // An Alera terminal exports the endpoint of its own Host, which
              // would take the events of a test that runs in one.
              'ALERA_AGENT_HOOK_ENDPOINT': '',
              'ALERA_AGENT_HOOK_RELAY': '',
            },
          );
          try {
            final stdout = child.stdout
                .transform(const Utf8Decoder(allowMalformed: true))
                .join();
            final stderr = child.stderr
                .transform(const Utf8Decoder(allowMalformed: true))
                .join();
            child.stdin.write(
              jsonEncode(<String, Object?>{
                'hook_event_name': eventName,
                'session_id': 'private-claude-session',
              }),
            );
            await child.stdin.close();
            final exitCode = await child.exitCode.timeout(
              const Duration(seconds: 25),
            );
            final output = await stdout;
            final errorOutput = await stderr;
            final safeHint = (output + ' ' + errorOutput)
                .replaceAll(isolatedHome.path, '<isolated-home>')
                .replaceAll('test-only-hook-token', '[redacted]')
                .trim();
            expect(
              exitCode,
              0,
              reason: safeHint.length > 450
                  ? safeHint.substring(0, 450)
                  : safeHint,
            );
          } finally {
            child.kill();
          }
        }

        await observed.future.timeout(const Duration(seconds: 5));
        expect(events, hasLength(2));
        for (var i = 0; i < events.length; i++) {
          final actual = events[i];
          expect(actual['method'], 'POST');
          expect(actual['path'], '/hook/claude');
          expect(actual['tokenValid'], isTrue);
          final body = Map<String, Object?>.from(actual['body']! as Map);
          expect(body['terminalSessionId'], 'private-session');
          expect(body['workspaceId'], 'private-workspace');
          expect(body['tabId'], 'private-tab');
          expect(
            body['hookEventName'],
            <String>['UserPromptSubmit', 'Stop'][i],
          );
          expect(body['version'], '1');
          expect(
            (body['payload'] as Map)['hook_event_name'],
            body['hookEventName'],
          );
        }
      },
      skip: !Platform.isWindows,
    );

    test(
      'reuses fallback copied resources while the source is unchanged',
      () async {
        final sourcePluginFile =
            File(p.join(home.path, '.claude', 'plugins', 'demo.md'))
              ..createSync(recursive: true)
              ..writeAsStringSync('plugin contents');
        final fallbackService = _serviceWithFailingResourceLinks(
          home: home,
          support: support,
        );

        final preparation = await _prepareAfterResourceInstall(fallbackService);
        final runtimeOnlyFile = File(
          p.join(preparation.runtimeHomePath, 'plugins', 'runtime-only.md'),
        )..writeAsStringSync('runtime-side change');
        final marker = File(
          p.join(preparation.runtimeHomePath, '.alera-copied-plugins.json'),
        );
        final markerBefore = marker.readAsStringSync();

        await _prepareAfterResourceInstall(fallbackService);

        expect(
          File(p.join(preparation.runtimeHomePath, 'plugins', 'demo.md'))
              .readAsStringSync(),
          sourcePluginFile.readAsStringSync(),
        );
        expect(runtimeOnlyFile.existsSync(), isTrue);
        expect(runtimeOnlyFile.readAsStringSync(), 'runtime-side change');
        expect(marker.readAsStringSync(), markerBefore);
      },
    );

    test(
      'refreshes fallback copied resources after the source changes',
      () async {
        final sourcePluginsPath = p.join(home.path, '.claude', 'plugins');
        File(p.join(sourcePluginsPath, 'demo.md'))
          ..createSync(recursive: true)
          ..writeAsStringSync('plugin contents');
        final fallbackService = _serviceWithFailingResourceLinks(
          home: home,
          support: support,
        );

        final preparation = await _prepareAfterResourceInstall(fallbackService);
        final runtimeOnlyFile = File(
          p.join(preparation.runtimeHomePath, 'plugins', 'runtime-only.md'),
        )..writeAsStringSync('runtime-side change');
        final marker = File(
          p.join(preparation.runtimeHomePath, '.alera-copied-plugins.json'),
        );
        final fingerprintBefore = _markerFingerprint(marker);

        File(p.join(sourcePluginsPath, 'new.md'))
            .writeAsStringSync('new source');
        await _prepareAfterResourceInstall(fallbackService);

        expect(runtimeOnlyFile.existsSync(), isFalse);
        expect(
          File(p.join(preparation.runtimeHomePath, 'plugins', 'new.md'))
              .existsSync(),
          isTrue,
        );
        expect(_markerFingerprint(marker), isNot(fingerprintBefore));
      },
    );

    test(
      'clears markers for linked resources and removes stale owned entries',
      () async {
        final sourcePlugins = Directory(p.join(home.path, '.claude', 'plugins'))
          ..createSync(recursive: true);
        File(p.join(sourcePlugins.path, 'demo.md')).writeAsStringSync('plugin');
        final preparation = await _prepareAfterResourceInstall(service);
        final marker = File(
          p.join(preparation.runtimeHomePath, '.alera-copied-plugins.json'),
        )..writeAsStringSync('{}\n');

        await _prepareAfterResourceInstall(service);

        expect(marker.existsSync(), isFalse);

        final sourceCommands = Directory(
          p.join(home.path, '.claude', 'commands'),
        )..createSync(recursive: true);
        File(p.join(sourceCommands.path, 'demo.md')).writeAsStringSync('cmd');
        await _prepareAfterResourceInstall(service);
        sourceCommands.deleteSync(recursive: true);
        await _prepareAfterResourceInstall(service);

        expect(
          FileSystemEntity.typeSync(
            p.join(preparation.runtimeHomePath, 'commands'),
            followLinks: false,
          ),
          FileSystemEntityType.notFound,
        );
      },
    );

    test(
      'copies linked resources and ignores malformed fallback markers',
      () async {
        final targetPath = p.join(home.path, 'missing-plugin-target.md');
        final sourcePlugins = Directory(p.join(home.path, '.claude', 'plugins'))
          ..createSync(recursive: true);
        Link(p.join(sourcePlugins.path, 'linked.md')).createSync(targetPath);
        final fallbackService = _serviceWithFailingResourceLinks(
          home: home,
          support: support,
        );

        final preparation = await _prepareAfterResourceInstall(fallbackService);
        final marker = File(
          p.join(preparation.runtimeHomePath, '.alera-copied-plugins.json'),
        )..writeAsStringSync('{bad');
        sourcePlugins.deleteSync(recursive: true);
        await _prepareAfterResourceInstall(fallbackService);

        expect(marker.existsSync(), isTrue);
        expect(
          FileSystemEntity.typeSync(
            p.join(preparation.runtimeHomePath, 'plugins'),
            followLinks: false,
          ),
          isNot(FileSystemEntityType.notFound),
        );
      },
    );

    test(
      'removes owned runtime resources when the source disappears',
      () async {
        final sourcePlugins = Directory(p.join(home.path, '.claude', 'plugins'))
          ..createSync(recursive: true);
        File(p.join(sourcePlugins.path, 'demo.md')).writeAsStringSync('plugin');

        final preparation = await _prepareAfterResourceInstall(service);
        sourcePlugins.deleteSync(recursive: true);
        await _prepareAfterResourceInstall(service);

        expect(
          FileSystemEntity.typeSync(
            p.join(preparation.runtimeHomePath, 'plugins'),
            followLinks: false,
          ),
          FileSystemEntityType.notFound,
        );
      },
    );

    test('handles broken source links and stale runtime links', () async {
      final runtimeHome = Directory(
        p.join(support.path, 'agent-runtime-homes', 'claude', 'home'),
      )..createSync(recursive: true);
      final sourcePlugins = Directory(p.join(home.path, '.claude', 'plugins'))
        ..createSync(recursive: true);
      File(p.join(sourcePlugins.path, 'demo.md')).writeAsStringSync('plugin');
      final wrongSource = Directory(p.join(root.path, 'wrong-plugins'))
        ..createSync(recursive: true);
      Link(p.join(runtimeHome.path, 'plugins')).createSync(wrongSource.path);
      final brokenSourcePath = p.join(home.path, '.claude', 'broken-link');
      Link(brokenSourcePath).createSync(p.join(root.path, 'missing-source'));
      File(p.join(runtimeHome.path, '.alera-copied-broken-link.json'))
          .writeAsStringSync('{}\n');

      await _prepareAfterResourceInstall(service);

      expect(
        FileSystemEntity.typeSync(
          p.join(runtimeHome.path, 'plugins'),
          followLinks: false,
        ),
        FileSystemEntityType.link,
      );
      expect(
        Link(p.join(runtimeHome.path, 'plugins')).targetSync(),
        sourcePlugins.path,
      );
      expect(
        File(p.join(runtimeHome.path, '.alera-copied-broken-link.json'))
            .existsSync(),
        isFalse,
      );
    });

    test(
      'accepts relative runtime links that already point to the source',
      () async {
        final runtimeHome = Directory(
          p.join(support.path, 'agent-runtime-homes', 'claude', 'home'),
        )..createSync(recursive: true);
        final sourcePlugins = Directory(p.join(home.path, '.claude', 'plugins'))
          ..createSync(recursive: true);
        File(p.join(sourcePlugins.path, 'demo.md')).writeAsStringSync('plugin');
        final relativeTarget = p.relative(
          sourcePlugins.path,
          from: runtimeHome.path,
        );
        Link(p.join(runtimeHome.path, 'plugins')).createSync(relativeTarget);
        final marker = File(
          p.join(runtimeHome.path, '.alera-copied-plugins.json'),
        )..writeAsStringSync('{}\n');

        await _prepareAfterResourceInstall(service);

        expect(marker.existsSync(), isFalse);
        expect(
          Link(p.join(runtimeHome.path, 'plugins')).targetSync(),
          relativeTarget,
        );
      },
    );

    test(
      'fingerprints nested fallback copies and deletes stale owned files',
      () async {
        final sourcePlugins = Directory(p.join(home.path, '.claude', 'plugins'))
          ..createSync(recursive: true);
        final nested = Directory(p.join(sourcePlugins.path, 'nested'))
          ..createSync();
        File(p.join(nested.path, 'demo.md')).writeAsStringSync('plugin');
        final legacyConfig = File(p.join(home.path, '.claude.json'))
          ..writeAsStringSync('{"projects":{}}\n');
        final fallbackService = _serviceWithFailingResourceLinks(
          home: home,
          support: support,
        );

        final preparation = await _prepareAfterResourceInstall(fallbackService);
        final pluginMarker = File(
          p.join(preparation.runtimeHomePath, '.alera-copied-plugins.json'),
        );
        final firstFingerprint = _markerFingerprint(pluginMarker);
        File(p.join(nested.path, 'next.md'))
            .writeAsStringSync('changed nested source');

        await _prepareAfterResourceInstall(fallbackService);
        expect(_markerFingerprint(pluginMarker), isNot(firstFingerprint));

        final runtimeLegacyConfig = File(
          p.join(preparation.runtimeHomePath, '.claude.json'),
        );
        expect(runtimeLegacyConfig.existsSync(), isTrue);
        legacyConfig.deleteSync();
        await _prepareAfterResourceInstall(fallbackService);

        expect(runtimeLegacyConfig.existsSync(), isFalse);
      },
    );

    test(
      'remove strips leftover managed hooks from user Claude settings',
      () async {
        final sourceSettingsPath = p.join(
          home.path,
          '.claude',
          'settings.json',
        );
        _writeJson(sourceSettingsPath, <String, Object?>{
          'hooks': <String, Object?>{
            'UserPromptSubmit': <Object?>[
              _userHook('echo user-hook'),
              <String, Object?>{
                'hooks': <Object?>[
                  <String, Object?>{
                    'type': 'command',
                    'command': "if [ -x '/tmp/alera-claude-hook.sh' ]; then ALERA_AGENT_HOOK_EVENT='UserPromptSubmit' /bin/sh '/home/user/.alera/agent-hooks/alera-claude-hook.sh'; fi",
                  },
                ],
              },
            ],
          },
        });

        await service.prepareForTerminalLaunch();
        final removed = await service.remove();

        expect(removed.state, ManagedAgentHookInstallState.notInstalled);
        expect(
          _managedCommandCount(
            _hooks(sourceSettingsPath),
            'alera-claude-hook.sh',
          ),
          0,
        );
        expect(
          _commandsFor(_hooks(sourceSettingsPath), 'UserPromptSubmit'),
          <String>['echo user-hook'],
        );
      },
    );

    test('remove deletes only managed runtime hooks', () async {
      final sourceSettingsPath = p.join(home.path, '.claude', 'settings.json');
      _writeJson(sourceSettingsPath, <String, Object?>{
        'hooks': <String, Object?>{
          'UserPromptSubmit': <Object?>[_userHook('echo user-hook')],
        },
      });

      final preparation = await service.prepareForTerminalLaunch();
      final removed = await service.remove();

      expect(removed.state, ManagedAgentHookInstallState.notInstalled);
      expect(
        _commandsFor(_hooks(sourceSettingsPath), 'UserPromptSubmit'),
        <String>['echo user-hook'],
      );
      final runtimeHooks = _hooks(
        p.join(preparation.runtimeHomePath, 'settings.json'),
      );
      expect(_commandsFor(runtimeHooks, 'UserPromptSubmit'), <String>[
        'echo user-hook',
      ]);
      expect(_managedCommandCount(runtimeHooks, 'alera-claude-hook.sh'), 0);
    });

    test(
      'install replaces stale managed hooks copied from source settings',
      () async {
        final staleManagedCommand = p.join(
          home.path,
          '.alera',
          'agent-hooks',
          'alera-claude-hook.sh',
        );
        final sourceSettingsPath = p.join(
          home.path,
          '.claude',
          'settings.json',
        );
        _writeJson(sourceSettingsPath, <String, Object?>{
          'hooks': <String, Object?>{
            'UserPromptSubmit': <Object?>[
              <String, Object?>{'command': staleManagedCommand},
            ],
            'Stop': <Object?>[
              <String, Object?>{
                'hooks': <Object?>[
                  <String, Object?>{'command': staleManagedCommand},
                  <String, Object?>{'command': 'echo user-stop'},
                ],
              },
            ],
          },
        });

        final preparation = await service.prepareForTerminalLaunch();

        final runtimeHooks = _hooks(
          p.join(preparation.runtimeHomePath, 'settings.json'),
        );
        expect(
          _commandsFor(runtimeHooks, 'Stop'),
          allOf(
            contains('echo user-stop'),
            isNot(contains(staleManagedCommand)),
          ),
        );
        expect(_managedCommandCount(runtimeHooks, 'alera-claude-hook.sh'), 9);
      },
    );

    test('reports invalid source settings as an error', () async {
      final sourceSettings = File(p.join(home.path, '.claude', 'settings.json'))
        ..createSync(recursive: true)
        ..writeAsStringSync('{not json');

      final status = await service.install();

      expect(status.state, ManagedAgentHookInstallState.error);
      expect(status.configPath, sourceSettings.path);
    });

    test(
      'copies legacy keychain credentials into the scoped runtime entry',
      () async {
        final keychain = _FakeClaudeKeychainCredentialsStore(
          legacyCredentials: '{"token":"legacy"}',
        );
        final keychainService = ClaudeRuntimeHomeService(
          homeDirectory: home.path,
          applicationSupportDirectory: () async => support,
          platform: .posix,
          environment: <String, String>{'HOME': home.path},
          keychainCredentialsStore: keychain,
        );

        final preparation = await keychainService.prepareForTerminalLaunch();

        expect(
          keychain.scopedCredentials[preparation.runtimeHomePath],
          '{"token":"legacy"}',
        );
        expect(keychain.deletedConfigDirs, isEmpty);
      },
    );

    test(
      'removes scoped runtime keychain credentials when legacy auth is missing',
      () async {
        final keychain = _FakeClaudeKeychainCredentialsStore();
        final keychainService = ClaudeRuntimeHomeService(
          homeDirectory: home.path,
          applicationSupportDirectory: () async => support,
          platform: .posix,
          environment: <String, String>{'HOME': home.path},
          keychainCredentialsStore: keychain,
        );

        final preparation = await keychainService.prepareForTerminalLaunch();

        expect(keychain.scopedCredentials, isEmpty);
        expect(keychain.deletedConfigDirs, <String>[
          preparation.runtimeHomePath,
        ]);
      },
    );

    test('ignores keychain sync failures', () async {
      final keychainService = ClaudeRuntimeHomeService(
        homeDirectory: home.path,
        applicationSupportDirectory: () async => support,
        platform: .posix,
        environment: <String, String>{'HOME': home.path},
        keychainCredentialsStore: _ThrowingClaudeKeychainCredentialsStore(),
      );

      final preparation = await keychainService.prepareForTerminalLaunch();

      expect(
        preparation.hookStatus.state,
        ManagedAgentHookInstallState.installed,
      );
    });

    test('throws when a home directory cannot be resolved', () {
      expect(
        () => ClaudeRuntimeHomeService(
          applicationSupportDirectory: () async => support,
          platform: .posix,
          environment: const <String, String>{},
          syncMacOSKeychainCredentials: false,
        ),
        throwsStateError,
      );
    });
  });
}

// Explicit Hook installation still mirrors resources; terminal launches do not.
Future<ClaudeRuntimeHomePreparation> _prepareAfterResourceInstall(
  ClaudeRuntimeHomeService service,
) async {
  await service.install();
  return service.prepareForTerminalLaunch();
}

ClaudeRuntimeHomeService _serviceWithFailingResourceLinks({
  required Directory home,
  required Directory support,
}) {
  return ClaudeRuntimeHomeService(
    homeDirectory: home.path,
    applicationSupportDirectory: () async => support,
    platform: .posix,
    environment: <String, String>{'HOME': home.path},
    syncMacOSKeychainCredentials: false,
    resourceLinkCreator: ({required sourcePath, required targetPath}) =>
        throw const FileSystemException('symlinks disabled'),
  );
}

final class _FakeClaudeKeychainCredentialsStore({
  final String? legacyCredentials,
}) implements ClaudeKeychainCredentialsStore {
  final scopedCredentials = <String, String>{};
  final deletedConfigDirs = <String>[];

  @override
  Future<String?> readLegacyCredentials() async => legacyCredentials;

  @override
  Future<void> writeScopedCredentials({
    required String configDir,
    required String credentials,
  }) async {
    scopedCredentials[configDir] = credentials;
  }

  @override
  Future<void> deleteScopedCredentials(String configDir) async {
    deletedConfigDirs.add(configDir);
    scopedCredentials.remove(configDir);
  }
}

final class _ThrowingClaudeKeychainCredentialsStore
    implements ClaudeKeychainCredentialsStore {
  @override
  Future<String?> readLegacyCredentials() async {
    throw const FileSystemException('keychain unavailable');
  }

  @override
  Future<void> writeScopedCredentials({
    required String configDir,
    required String credentials,
  }) async {}

  @override
  Future<void> deleteScopedCredentials(String configDir) async {}
}
