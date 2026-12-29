import 'package:alera/src/features/ai_assist/application/ai_assist_registry.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launcher.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/settings/domain/editor_syntax_theme_catalog.dart';
import 'package:alera/src/features/settings/domain/terminal_theme_catalog.dart';
import 'package:dart_mappable/dart_mappable.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('AleraSettings', () {
    test('terminal defaults match current hardcoded terminal behavior', () {
      const terminal = TerminalSettings.defaults;

      expect(terminal.fontFamily, 'JetBrains Mono');
      expect(terminal.fontSize, 13);
      expect(terminal.fontWeight, 400);
      expect(terminal.lineHeight, 1.3);
      expect(terminal.padding, 12);
      expect(terminal.paddingX, 12);
      expect(terminal.paddingY, 12);
      expect(terminal.cursorShape, TerminalCursorShape.block);
      expect(terminal.cursorBlink, isFalse);
      expect(terminal.cursorOpacity, 1);
      expect(terminal.themeName, TerminalThemeNames.aleraDark);
      expect(terminal.backgroundOpacity, 1);
      expect(terminal.wordSeparators, isNull);
      expect(terminal.colorOverrides.isEmpty, isTrue);
      expect(terminal.scrollbackLines, 10000);
      expect(terminal.outputRefreshFps, 20);
      expect(terminal.tuiScrollSensitivity, 1);
      expect(terminal.clipboardOnSelect, isFalse);
      expect(terminal.allowOsc52Clipboard, isFalse);
      expect(terminal.showComposerByDefault, isFalse);
      expect(terminal.toolbarCorner, TerminalToolbarCorner.topRight);
      expect(terminal.hostEmptyShutdownDelaySeconds, 30);
      expect(terminal.hostDetachedSessionShutdownDelaySeconds, 60 * 60);
      expect(terminal.hostScrollbackBytes, 10 * 1000 * 1000);
      expect(terminal.keepRuntimeOpenOnAppQuit, isFalse);
    });

    test('general safety defaults are conservative', () {
      const general = GeneralSettings.defaults;

      expect(general.confirmProjectRemoval, isTrue);
      expect(general.confirmWorkspaceRemoval, isTrue);
      expect(general.keepAliveEnabled, isFalse);
      expect(general.showTrayIcon, isTrue);
      expect(general.showDockBadge, isTrue);
      expect(general.showTrayBadge, isTrue);
      expect(general.showPullRequestStatusInSidebar, isTrue);
      expect(general.pullRequestFailureNotificationsEnabled, isFalse);
      expect(general.autoArchiveWorkspacesAfterDays, 30);
    });

    test('agent defaults are conservative', () {
      const agents = AgentSettings.defaults;

      expect(agents.agentStatusHooks.codex, isFalse);
      expect(agents.agentStatusHooks.claude, isFalse);
      expect(agents.agentStatusHooks.copilot, isFalse);
      expect(agents.agentStatusHooks.cursor, isFalse);
      expect(agents.agentStatusHooks.agy, isFalse);
      expect(agents.agentStatusHooks.opencode, isFalse);
      expect(agents.agentStatusHooks.opencode2, isFalse);
      expect(agents.agentStatusHooks.pi, isFalse);
      expect(agents.agentStatusHooks.amp, isFalse);
      expect(agents.agentStatusHooks.grok, isFalse);
      expect(agents.agentStatusHooks.fx, isFalse);
      expect(agents.agentStatusHooks.anyEnabled, isFalse);
      expect(agents.agentStatusNotificationsEnabled, isFalse);
      expect(agents.keepComputerAwakeWhileAgentsWork, isFalse);
      expect(agents.showTabTitlesInSidebar, isFalse);
      expect(agents.showTaskSummariesInSidebar, isFalse);
      expect(
        AgentSettings.fromJson(<String, Object?>{
          'showTabTitlesInSidebar': true,
        }).showTaskSummariesInSidebar,
        isFalse,
        reason: 'Old settings cannot silently opt into multiline summaries',
      );
      expect(agents.defaultAgentProfileId, isNull);
      expect(agents.agentExecutablePaths, isEmpty);
      expect(agents.executablePathFor('devin'), isNull);
      expect(agents.gitBashExecutablePath, isNull);
    });

    test('editor defaults match current editor behavior', () {
      const editor = EditorSettings.defaults;

      expect(editor.tabSize, 4);
      expect(editor.twoRowTabs, isFalse);
      expect(editor.themeName, EditorSyntaxThemeNames.alera);
      expect(editor.autosaveEnabled, isFalse);
      expect(editor.autosaveDelaySeconds, 1);
      expect(
        editor.quickOpenExcludedDirectories,
        EditorSettings.defaultQuickOpenExcludedDirectories,
      );
      expect(
        editor.quickOpenExcludedDirectories,
        containsAll(<String>[
          'vendor',
          'vendor-bin',
          '.phpunit.cache',
          'coverage',
          'bin',
          'obj',
          '.vs',
          'packages',
          'TestResults',
          'BenchmarkDotNet.Artifacts',
          'artifacts',
        ]),
      );
      expect(editor.effectiveAutosaveDelaySeconds, 1);
      expect(editor.autosaveDebounce, const Duration(seconds: 1));
      expect(editor.externalEditor, ExternalEditorKind.zed);
      expect(editor.codeOpenTarget, CodeOpenTarget.alera);
      expect(editor.externalEditorExecutablePaths, isEmpty);
      expect(
        editor.externalEditorWorkspaceMode,
        ExternalEditorWorkspaceMode.newWindow,
      );
      expect(editor.autoOpenNewWorkspacesExternally, isFalse);
    });

    test('backward-compatible editor settings use autosave defaults', () {
      final editor = EditorSettings.fromJson(<String, Object?>{
        'tabSize': 2,
        'themeName': EditorSyntaxThemeNames.monokai,
      });

      expect(editor.tabSize, 2);
      expect(editor.twoRowTabs, isFalse);
      expect(editor.themeName, EditorSyntaxThemeNames.monokai);
      expect(editor.autosaveEnabled, isFalse);
      expect(editor.autosaveDelaySeconds, 1);
      expect(
        editor.quickOpenExcludedDirectories,
        EditorSettings.defaultQuickOpenExcludedDirectories,
      );
      expect(editor.externalEditor, ExternalEditorKind.zed);
      expect(editor.codeOpenTarget, CodeOpenTarget.alera);
      expect(editor.externalEditorExecutablePaths, isEmpty);
      expect(
        editor.externalEditorWorkspaceMode,
        ExternalEditorWorkspaceMode.newWindow,
      );
      expect(editor.autoOpenNewWorkspacesExternally, isFalse);
    });

    test('two-row tab preference is persisted', () {
      final editor = EditorSettings.defaults.copyWith(twoRowTabs: true);
      final restored = EditorSettings.fromJson(editor.toMap());
      expect(restored.twoRowTabs, isTrue);
    });

    test('legacy Zed-only editor settings migrate to the generic shape', () {
      final editor = EditorSettings.fromJson(<String, Object?>{
        'externalEditor': 'zed',
        'codeOpenTarget': 'zed',
        'zedExecutableMode': 'custom',
        'zedExecutablePath': r'C:\Tools\zed.exe',
        'autoOpenNewWorkspacesInZed': true,
      });

      expect(editor.externalEditor, ExternalEditorKind.zed);
      expect(editor.codeOpenTarget, CodeOpenTarget.external);
      expect(editor.externalEditorExecutablePaths, <String, String>{
        'zed': r'C:\Tools\zed.exe',
      });
      expect(editor.executablePathFor(.zed), r'C:\Tools\zed.exe');
      expect(editor.executablePathFor(.vscode), isNull);
      expect(editor.autoOpenNewWorkspacesExternally, isTrue);
    });

    test('bounds persisted autosave delay before scheduling', () {
      expect(
        EditorSettings(autosaveDelaySeconds: 0).effectiveAutosaveDelaySeconds,
        EditorSettings.minAutosaveDelaySeconds,
      );
      expect(
        EditorSettings(autosaveDelaySeconds: 999).effectiveAutosaveDelaySeconds,
        EditorSettings.maxAutosaveDelaySeconds,
      );
    });

    test('AI Assist defaults cover Alera agents conservatively', () {
      const ai = AiAssistSettings.defaults;

      expect(ai.enabled, isTrue);
      expect(ai.agent, 'codex');
      expect(ai.timeoutSeconds, 120);
      expect(ai.customCommand, isEmpty);
      expect(ai.modelForType(AgentType.codex), isNull);
      expect(selectableAiAssistAgentTypes.length, 13);
    });

    test('small settings fragments round-trip through json', () {
      final diagnostics = DiagnosticsSettings.fromJson(<String, Object?>{
        'logLevel': 'debug',
        'crashReportingEnabled': true,
      });
      expect(diagnostics.logLevel, DiagnosticsLogLevel.debug);
      expect(diagnostics.crashReportingEnabled, isTrue);

      final overrides = TerminalColorOverrides.fromJson(<String, Object?>{
        'foreground': '#ffffff',
        'selection': '#123456',
      });
      final general = GeneralSettings.fromJson(<String, Object?>{
        'workspaceDirectory': '/tmp/workspaces',
        'starClicked': true,
        'confirmProjectRemoval': false,
        'confirmWorkspaceRemoval': true,
        'autoArchiveWorkspacesAfterDays': 7,
      });
      final agents = AgentSettings.fromJson(<String, Object?>{
        'agentStatusHooks': <String, Object?>{
          'codex': true,
          'copilot': true,
          'cursor': true,
          'opencode': true,
          'amp': true,
        },
        'agentStatusNotificationsEnabled': true,
        'keepComputerAwakeWhileAgentsWork': true,
        'showTabTitlesInSidebar': true,
        'showTaskSummariesInSidebar': true,
        'defaultAgentProfileId': 'prof_1',
      });

      expect(overrides.foreground, '#ffffff');
      expect(overrides.selection, '#123456');
      expect(general.workspaceDirectory, '/tmp/workspaces');
      expect(general.starClicked, isTrue);
      expect(general.showTrayIcon, isTrue);
      expect(general.showDockBadge, isTrue);
      expect(general.showPullRequestStatusInSidebar, isTrue);
      expect(general.pullRequestFailureNotificationsEnabled, isFalse);
      expect(general.autoArchiveWorkspacesAfterDays, 7);
      expect(agents.agentStatusHooks.codex, isTrue);
      expect(agents.agentStatusHooks.claude, isFalse);
      expect(agents.agentStatusHooks.copilot, isTrue);
      expect(agents.agentStatusHooks.cursor, isTrue);
      expect(agents.agentStatusHooks.agy, isFalse);
      expect(agents.agentStatusHooks.opencode, isTrue);
      expect(agents.agentStatusHooks.pi, isFalse);
      expect(agents.agentStatusHooks.amp, isTrue);
      expect(agents.agentStatusNotificationsEnabled, isTrue);
      expect(agents.keepComputerAwakeWhileAgentsWork, isTrue);
      expect(agents.showTabTitlesInSidebar, isTrue);
      expect(agents.showTaskSummariesInSidebar, isTrue);
      expect(agents.defaultAgentProfileId, 'prof_1');

      final hooks = AgentStatusHookSettings.fromJson(<String, Object?>{
        'claude': true,
        'pi': true,
      });
      expect(hooks.claude, isTrue);
      expect(hooks.pi, isTrue);
      expect(hooks.grok, isFalse);
      expect(hooks.fx, isFalse);
      expect(hooks.anyEnabled, isTrue);
    });

    test('fromJson requires the current top-level schema', () {
      expect(
        () => AleraSettings.fromJson(<String, Object?>{
          'general': <String, Object?>{
            'confirmProjectRemoval': false,
            'confirmWorkspaceRemoval': false,
          },
        }),
        throwsA(isA<MapperException>()),
      );
    });

    test('fromJson rejects invalid terminal field types', () {
      expect(
        () => AleraSettings.fromJson(<String, Object?>{
          'general': <String, Object?>{
            'confirmProjectRemoval': true,
            'confirmWorkspaceRemoval': true,
            'starClicked': false,
          },
          'terminal': <String, Object?>{
            'fontFamily': 'JetBrains Mono',
            'fontSize': 'large',
            'fontWeight': 400,
            'lineHeight': 1.3,
            'paddingX': 12,
            'paddingY': 12,
            'cursorShape': 'block',
            'cursorBlink': false,
            'cursorOpacity': 1,
            'themeName': TerminalThemeNames.aleraDark,
            'backgroundOpacity': 1,
            'colorOverrides': <String, Object?>{},
            'scrollbackLines': 10000,
            'hostEmptyShutdownDelaySeconds': 30,
            'hostDetachedSessionShutdownDelaySeconds': 60 * 60,
            'hostScrollbackBytes': 10 * 1000 * 1000,
          },
          'keyboard': <String, Object?>{
            'terminalPolicy': 'appFirst',
            'overrides': <String, Object?>{},
          },
        }),
        throwsA(isA<MapperException>()),
      );
    });

    test('terminal parsing preserves current-schema values', () {
      final restored = TerminalSettings.fromJson(<String, Object?>{
        'fontFamily': 'SF Mono',
        'fontSize': 18,
        'fontWeight': 600,
        'lineHeight': 1.5,
        'paddingX': 6,
        'paddingY': 10,
        'cursorShape': 'underline',
        'cursorBlink': true,
        'cursorOpacity': 0.6,
        'themeName': TerminalThemeNames.dracula,
        'backgroundOpacity': 0.85,
        'wordSeparators': ' /',
        'colorOverrides': <String, Object?>{'cursor': '#abcdef'},
        'scrollbackLines': 15000,
        'outputRefreshFps': 45,
        'tuiScrollSensitivity': 4,
        'clipboardOnSelect': true,
        'allowOsc52Clipboard': true,
        'showComposerByDefault': true,
        'toolbarCorner': 'bottomLeft',
        'hostEmptyShutdownDelaySeconds': 45,
        'hostDetachedSessionShutdownDelaySeconds': 600,
        'hostScrollbackBytes': 16 * 1000 * 1000,
        'keepRuntimeOpenOnAppQuit': false,
      });

      expect(restored.fontSize, 18);
      expect(restored.fontWeight, 600);
      expect(restored.paddingX, 6);
      expect(restored.paddingY, 10);
      expect(restored.cursorShape, TerminalCursorShape.underline);
      expect(restored.wordSeparators, ' /');
      expect(restored.colorOverrides.cursor, '#abcdef');
      expect(restored.scrollbackLines, 15000);
      expect(restored.outputRefreshFps, 45);
      expect(restored.tuiScrollSensitivity, 4);
      expect(restored.clipboardOnSelect, isTrue);
      expect(restored.allowOsc52Clipboard, isTrue);
      expect(restored.showComposerByDefault, isTrue);
      expect(restored.toolbarCorner, TerminalToolbarCorner.bottomLeft);
      expect(restored.hostEmptyShutdownDelaySeconds, 45);
      expect(restored.hostDetachedSessionShutdownDelaySeconds, 600);
      expect(restored.hostScrollbackBytes, 16 * 1000 * 1000);
      expect(restored.keepRuntimeOpenOnAppQuit, isFalse);
    });

    test(
      'legacy stopRuntimeOnAppQuit migrates to keepRuntimeOpenOnAppQuit',
      () {
        final keptOpen = TerminalSettings.fromJson(<String, Object?>{
          'fontFamily': 'JetBrains Mono',
          'fontSize': 13,
          'lineHeight': 1.3,
          'cursorShape': 'block',
          'scrollbackLines': 10000,
          'stopRuntimeOnAppQuit': false,
        });
        final stoppedOnQuit = TerminalSettings.fromJson(<String, Object?>{
          'fontFamily': 'JetBrains Mono',
          'fontSize': 13,
          'lineHeight': 1.3,
          'cursorShape': 'block',
          'scrollbackLines': 10000,
          'stopRuntimeOnAppQuit': true,
        });
        final omittedQuitFlag = TerminalSettings.fromJson(<String, Object?>{
          'fontFamily': 'JetBrains Mono',
          'fontSize': 13,
          'lineHeight': 1.3,
          'cursorShape': 'block',
          'scrollbackLines': 10000,
        });

        expect(keptOpen.keepRuntimeOpenOnAppQuit, isTrue);
        expect(stoppedOnQuit.keepRuntimeOpenOnAppQuit, isFalse);
        expect(omittedQuitFlag.keepRuntimeOpenOnAppQuit, isTrue);
        expect(omittedQuitFlag.toolbarCorner, TerminalToolbarCorner.topRight);
      },
    );

    test('terminal parsing rejects missing required fields', () {
      expect(
        () => TerminalSettings.fromJson(<String, Object?>{
          'fontFamily': 'JetBrains Mono',
          'fontSize': 13,
        }),
        throwsA(isA<MapperException>()),
      );
    });

    test('editor parsing preserves old settings without theme name', () {
      final restored = EditorSettings.fromJson(<String, Object?>{'tabSize': 2});

      expect(restored.tabSize, 2);
      expect(restored.themeName, EditorSyntaxThemeNames.alera);
    });

    test('legacy blob lifts agent keys from general into agents', () {
      final restored = AleraSettings.fromJson(<String, Object?>{
        'general': <String, Object?>{
          'workspaceDirectory': '/tmp/workspaces',
          'starClicked': true,
          'confirmProjectRemoval': false,
          'confirmWorkspaceRemoval': true,
          'agentStatusHooks': <String, Object?>{'codex': true, 'pi': true},
          'agentStatusNotificationsEnabled': true,
          'keepComputerAwakeWhileAgentsWork': true,
        },
        'terminal': Map<String, Object?>.from(
          TerminalSettings.defaults.toMap(),
        ),
        'keyboard': <String, Object?>{
          'terminalPolicy': 'appFirst',
          'overrides': <String, Object?>{},
        },
      });

      expect(restored.general.workspaceDirectory, '/tmp/workspaces');
      expect(restored.general.confirmProjectRemoval, isFalse);
      expect(restored.agents.agentStatusHooks.codex, isTrue);
      expect(restored.agents.agentStatusHooks.pi, isTrue);
      expect(restored.agents.agentStatusHooks.claude, isFalse);
      expect(restored.agents.agentStatusNotificationsEnabled, isTrue);
      expect(restored.agents.keepComputerAwakeWhileAgentsWork, isTrue);
    });

    test('legacy blob without agent keys decodes with agent defaults', () {
      final restored = AleraSettings.fromJson(<String, Object?>{
        'general': <String, Object?>{
          'confirmProjectRemoval': true,
          'confirmWorkspaceRemoval': true,
          'starClicked': false,
        },
        'terminal': Map<String, Object?>.from(
          TerminalSettings.defaults.toMap(),
        ),
        'keyboard': <String, Object?>{
          'terminalPolicy': 'appFirst',
          'overrides': <String, Object?>{},
        },
      });

      expect(restored.agents, AgentSettings.defaults);
    });

    test('mixed blob prefers the agents sub-map over legacy general keys', () {
      final restored = AleraSettings.fromJson(<String, Object?>{
        'general': <String, Object?>{
          'confirmProjectRemoval': true,
          'confirmWorkspaceRemoval': true,
          'starClicked': false,
          'agentStatusHooks': <String, Object?>{'codex': true},
          'agentStatusNotificationsEnabled': true,
        },
        'agents': <String, Object?>{
          'agentStatusHooks': <String, Object?>{'claude': true},
          'agentStatusNotificationsEnabled': false,
        },
        'terminal': Map<String, Object?>.from(
          TerminalSettings.defaults.toMap(),
        ),
        'keyboard': <String, Object?>{
          'terminalPolicy': 'appFirst',
          'overrides': <String, Object?>{},
        },
      });

      expect(restored.agents.agentStatusHooks.codex, isFalse);
      expect(restored.agents.agentStatusHooks.claude, isTrue);
      expect(restored.agents.agentStatusNotificationsEnabled, isFalse);
    });

    test(
      'normalizes terminal hex colors only for valid current-schema values',
      () {
        expect(normalizeTerminalHexColor('#ABCDEF'), '#abcdef');
        expect(normalizeTerminalHexColor('123456'), '#123456');
        expect(normalizeTerminalHexColor(''), isNull);
        expect(normalizeTerminalHexColor(42), isNull);
      },
    );
  });

  test('names the toolbar corners and looks up an executable override', () {
    expect(
      <String>[for (final corner in TerminalToolbarCorner.values) corner.label],
      <String>['Top Left', 'Top Right', 'Bottom Left', 'Bottom Right'],
    );
    final settings = AgentSettings.defaults.copyWith(
      agentExecutablePaths: <String, String>{
        'claude': ' /bin/x ',
        'codex': ' ',
      },
    );
    expect(settings.executablePathFor('claude'), '/bin/x');
    expect(settings.executablePathFor('codex'), isNull);
    expect(settings.executablePathFor('vibe'), isNull);
  });

  test('reads the hook of each agent', () {
    const hooks = AgentStatusHookSettings(
      values: <String, bool>{'devin': true, 'vibe': true},
    );
    expect(hooks.devin, isTrue);
    expect(hooks.vibe, isTrue);
    expect(hooks.codex, isFalse);
  });
}
