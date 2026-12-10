import 'dart:convert';

import 'package:alera/src/features/settings/application/settings_repository.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launcher.dart';
import 'package:alera/src/features/settings/domain/settings_ownership.dart';
import 'package:alera_configuration/alera_configuration.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/ai_dictation/domain/ai_dictation_settings.dart';
import 'package:alera/src/features/ai_dictation/infra/ai_dictation_model_store.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/text_actions/domain/text_actions_settings.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';

class RuntimeSettingsRepository({
  required final RuntimeHostClient client,
  required final SettingsRepository legacyRepository,
  final Future<void> Function()? beforeAccess,
  final AiDictationModelStore? modelStore,
}) implements SettingsRepository {
  Map<String, Object?>? _lastLoadedPortable;
  Map<String, Object?>? _lastLoadedRuntime;
  bool _sharedDesktopAvailable = false;
  bool _sharedQuotaPinsAvailable = false;
  bool _sharedExternalEditorAvailable = false;
  bool _sharedBuiltinMcpAvailable = false;
  Set<String> _sharedDictationPaths = const {};
  Set<String> _sharedTerminalAppearancePaths = const {};
  String? _publishedAgentExecutablePaths;

  @override
  Future<AleraSettings> load() async {
    var legacy = await legacyRepository.load();
    _sharedDesktopAvailable = false;
    _sharedQuotaPinsAvailable = false;
    _sharedExternalEditorAvailable = false;
    _sharedBuiltinMcpAvailable = false;
    _sharedDictationPaths = const {};
    _sharedTerminalAppearancePaths = const {};
    // Never show a cached MCP state when the Host cannot confirm it.
    legacy = legacy.copyWith(
      agents: legacy.agents.copyWith(builtinMcpEnabled: null),
    );
    try {
      await beforeAccess?.call();
      await _publishAgentExecutablePaths(legacy, force: true);
      if (await _supportsConfiguration()) {
        await client.runtimeRequest('configuration.settings.seed', {
          'settings': legacy.toPortableConfigurationMap(),
        });
        final portable = jsonMap(
          await client.runtimeRequest('configuration.settings.get'),
        );
        final keyboard = jsonMap(portable['keyboard']);
        keyboard['overrides'] = jsonMap(keyboard['overrides'])
          ..removeWhere(
            (key, _) => !KeyboardActionId.values.any((id) => id.name == key),
          );
        portable['keyboard'] = keyboard;
        legacy = AleraSettings.fromJson(
          applyDesktopSettings(
            legacy.toMap(),
            portable,
            defaults: AleraSettings.defaults.toMap(),
          ),
        );
      }
      // Import Classic local UI preferences once, then read the single
      // Rust-owned value. Late Classic migration must not replace a value
      // that GPUI has already saved.
      var sharedDesktop = <String, Object?>{};
      try {
        final imported = _asMap(
          await client.runtimeRequest('desktopSettings.seedLocal', {
            'values': {
              'general.language': legacy.general.language.name,
              'general.autoGitFetchEnabled': legacy.general.autoGitFetchEnabled,
              'general.autoGitFetchIntervalMinutes':
                  legacy.general.autoGitFetchIntervalMinutes,
              'editor.twoRowTabs': legacy.editor.twoRowTabs,
            },
          }),
        );
        sharedDesktop = _asMap(imported['values']);
        _sharedDesktopAvailable = true;
        // Preserve the explicit legacy login-shell choice on first contact.
        // A late Classic start must not overwrite GPUI's Host-owned value.
        if (sharedDesktop.containsKey('terminal.loginShell')) {
          try {
            final shellSeed = _asMap(await client.runtimeRequest(
              'desktopSettings.seedLocal',
              {'values': {'terminal.loginShell': legacy.terminal.loginShell}},
            ));
            sharedDesktop = _asMap(shellSeed['values']);
          } catch (_) {
            sharedDesktop.remove('terminal.loginShell');
          }
        }
        final terminalLocal = <String,Object?>{
          if (sharedDesktop.containsKey('terminal.hostScrollbackBytes'))
            'terminal.hostScrollbackBytes': legacy.terminal.hostScrollbackBytes.clamp(1000000,256000000),
          if (sharedDesktop.containsKey('terminal.outputRefreshFps'))
            'terminal.outputRefreshFps': legacy.terminal.outputRefreshFps.clamp(5,120),
          if (sharedDesktop.containsKey('terminal.bufferBudgetMegabytes'))
            'terminal.bufferBudgetMegabytes': legacy.terminal.bufferBudgetMegabytes.clamp(0,4096),
          if (sharedDesktop.containsKey('terminal.hostEmptyShutdownDelaySeconds'))
            'terminal.hostEmptyShutdownDelaySeconds': legacy.terminal.hostEmptyShutdownDelaySeconds.clamp(5,3600),
          if (sharedDesktop.containsKey('terminal.hostDetachedSessionShutdownDelaySeconds'))
            'terminal.hostDetachedSessionShutdownDelaySeconds': legacy.terminal.hostDetachedSessionShutdownDelaySeconds.clamp(5,86400),
        };
        if (terminalLocal.isNotEmpty) {
          try {
            final migrated = _asMap(await client.runtimeRequest(
              'desktopSettings.seedLocal', {'values':terminalLocal},
            ));
            sharedDesktop = _asMap(migrated['values']);
          } catch (_) {
            for (final key in terminalLocal.keys) {
              sharedDesktop.remove(key);
            }
          }
        }
        // The external editor choice is local-only and never contains an
        // executable path. Seed it separately so older Hosts that lack this
        // reviewed enum continue to synchronize existing shared fields.
        if (sharedDesktop.containsKey('editor.externalEditor')) {
          try {
            final editorSeed = _asMap(
              await client.runtimeRequest('desktopSettings.seedLocal', {
                'values': {
                  'editor.externalEditor': legacy.editor.externalEditor.name,
                },
              }),
            );
            sharedDesktop = _asMap(editorSeed['values']);
            _sharedExternalEditorAvailable =
                sharedDesktop['editor.externalEditor'] is String;
          } catch (_) {
            sharedDesktop.remove('editor.externalEditor');
          }
        }
        // Migrate the Classic per-account quota pins into the same Rust owner
        // as GPUI. The Host seeds only absent values, so a GPUI edit wins over
        // a late Classic start. Older Hosts still keep Classic's Drift pins.
        if (sharedDesktop.containsKey('agents.quotaUnpinnedKeys')) {
          try {
            final quotaSeed = _asMap(
              await client.runtimeRequest('desktopSettings.seedLocal', {
                'values': {
                  'agents.quotaUnpinnedKeys': legacy.agents.quotas
                      .forHost('local')
                      .unpinnedQuotaKeys,
                },
              }),
            );
            sharedDesktop = _asMap(quotaSeed['values']);
            _sharedQuotaPinsAvailable =
                sharedDesktop['agents.quotaUnpinnedKeys'] is List;
          } catch (_) {
            // Backward-compatible with older Host versions.
          }
        }
        // The model choice is local to this machine, not cloud-synced. The
        // first Classic contact migrates a known legacy choice exactly once.
        if (sharedDesktop.containsKey('aiDictation.localModelId')) {
          try {
            final id = AiDictationModelStore.modelForId(
              legacy.aiDictation.localModelId,
            );
            final modelSeed = _asMap(
              await client.runtimeRequest('desktopSettings.seedLocal', {
                'values': {
                  'aiDictation.localModelId':
                      AiDictationModelStore.models.any(
                        (model) => model.id == id,
                      )
                      ? id
                      : AiDictationModelStore.modelId,
                },
              }),
            );
            sharedDesktop = _asMap(modelSeed['values']);
          } catch (_) {
            sharedDesktop.remove('aiDictation.localModelId');
          }
        }
      } catch (_) {
        // A running older Host cannot synchronize shared preferences yet.
        // Keep Classic's Drift values rather than breaking Settings startup.
      }
      _sharedBuiltinMcpAvailable =
          sharedDesktop['agents.builtinMcpEnabled'] is bool;
      // Field-level negotiation keeps older Hosts and malformed legacy
      // preferences on Classic's existing portable save route.
      _sharedDictationPaths = {
        for (final path in _dictationSharedPaths)
          if (sharedDesktop.containsKey(path)) path,
      };
      _sharedTerminalAppearancePaths = {
        for (final path in _terminalAppearanceSharedPaths)
          if (sharedDesktop.containsKey(path)) path,
      };
      final payload = await client.runtimeRequest('runtimeSettings.get');
      final runtime = _asMap(payload);
      if (!runtime.containsKey('workspaceDirectory')) {
        final effective = _applySharedDesktopValues(legacy, sharedDesktop);
        _lastLoadedPortable = effective.toPortableConfigurationMap();
        _lastLoadedRuntime = effective.toRuntimeOperationalMap();
        return effective;
      }
      final legacyLocalQuotas = legacy.agents.quotas.forHost('local');
      final runtimeAiAssist = _asMap(runtime['aiTextGeneration']);
      final sharedAiAssist = runtimeAiAssist.isEmpty
          ? legacy.aiAssist
          : AiAssistSettings.fromJson(runtimeAiAssist).copyWith(
              discoveredModelsByAgent: legacy.aiAssist.discoveredModelsByAgent,
              discoveredDefaultModelByAgent:
                  legacy.aiAssist.discoveredDefaultModelByAgent,
            );
      final runtimeTextActions = _asMap(runtime['textActions']);
      final sharedTextActions = runtimeTextActions.isEmpty
          ? legacy.textActions
          : TextActionsSettings.fromJson(runtimeTextActions);
      final defaultAgentProfileId = runtime.containsKey('defaultAgentProfileId')
          ? _optionalRuntimeString(runtime['defaultAgentProfileId'])
          : legacy.agents.defaultAgentProfileId;
      final resolved = legacy.copyWith(
        general: legacy.general.copyWith(
          workspaceDirectory: runtime['workspaceDirectory'] as String?,
          confirmProjectRemoval:
              runtime['confirmProjectRemoval'] as bool? ??
              legacy.general.confirmProjectRemoval,
          confirmWorkspaceRemoval:
              runtime['confirmWorkspaceRemoval'] as bool? ??
              legacy.general.confirmWorkspaceRemoval,
          autoArchiveWorkspacesAfterDays:
              (runtime['autoArchiveWorkspacesAfterDays'] as num?)?.toInt() ??
              legacy.general.autoArchiveWorkspacesAfterDays,
        ),
        agents: legacy.agents.copyWith(
          defaultAgentProfileId: defaultAgentProfileId,
          agentStatusHooks: .fromJson(_asMap(runtime['agentStatusHooks'])),
          quotas: legacy.agents.quotas.withHost(
            'local',
            // The runtime host stores only the quota fields it needs to fetch
            // usage, so UI-only fields must survive the merge from the local
            // repository or every runtimeSettingsChanged event resets them.
            AgentQuotaHostSettings.fromJson(
              _asMap(runtime['agentQuotas']),
            ).copyWith(
              selectedClaudeProfile: legacyLocalQuotas.selectedClaudeProfile,
              selectedCodexProfile: legacyLocalQuotas.selectedCodexProfile,
              unpinnedQuotaKeys: legacyLocalQuotas.unpinnedQuotaKeys,
            ),
          ),
        ),
        aiAssist: sharedAiAssist,
        textActions: sharedTextActions,
      );
      final effective = _applySharedDesktopValues(resolved, sharedDesktop);
      _lastLoadedPortable = effective.toPortableConfigurationMap();
      _lastLoadedRuntime = effective.toRuntimeOperationalMap();
      await legacyRepository.save(effective);
      return effective;
    } catch (_) {
      _lastLoadedPortable = legacy.toPortableConfigurationMap();
      _lastLoadedRuntime = legacy.toRuntimeOperationalMap();
      return legacy;
    }
  }

  /// Write only user-edited fields to the Rust Host with field-scoped CAS.
  /// Existing installations without desktopSettings support keep legacy
  /// persistence until both app binaries can be upgraded together.
  Future<void> compareAndSetSharedDesktopChanges(
    AleraSettings previous,
    AleraSettings next,
  ) async {
    if (!_sharedDesktopAvailable) return;
    final changes = <Map<String, Object?>>[];
    for (final path in [..._sharedDesktopPaths, ..._sharedDictationPaths, ..._sharedTerminalAppearancePaths]) {
      if (path == 'editor.externalEditor' && !_sharedExternalEditorAvailable) {
        continue;
      }
      if (path == 'agents.builtinMcpEnabled' && !_sharedBuiltinMcpAvailable) {
        if (previous.agents.builtinMcpEnabled !=
            next.agents.builtinMcpEnabled) {
          throw StateError(
            'Built-in MCP settings require an updated Runtime Host',
          );
        }
        continue;
      }
      if (path == 'agents.quotaUnpinnedKeys' && !_sharedQuotaPinsAvailable) {
        continue;
      }
      final expected = _sharedDesktopValue(previous, path);
      final value = _sharedDesktopValue(next, path);
      // List-valued shared fields (Quick Open excluded names) must use
      // structural comparison, not Dart List identity.
      if (jsonEncode(expected) == jsonEncode(value)) continue;
      changes.add({'path': path, 'expectedValue': expected, 'value': value});
    }
    if (changes.isNotEmpty) {
      // All changed values (local, portable and runtime) commit atomically.
      Future<void> commit() async {
        await client.runtimeRequest('desktopSettings.compareAndSetBatch', {
          'changes': changes,
        });
      }

      final modelChanged = changes.any(
        (change) => change['path'] == 'aiDictation.localModelId',
      );
      final store = modelStore;
      if (modelChanged && store != null) {
        // Selection and deletion use the same per-model lease. A preference
        // may be set to a not-yet-installed default when resetting settings.
        await store.withModelAccess(
          next.aiDictation.localModelId,
          commit,
          requireInstalled: false,
        );
      } else {
        await commit();
      }
    }
  }

  /// Authoritative MCP scalar reads deliberately bypass the legacy Drift
  /// fallback: a disconnected Host must fail closed rather than acknowledge
  /// a stale value from another Flutter window. Only reviewed setting paths
  /// are returned; never expose a whole configuration document.
  Future<Object> readAuthoritativeMcpSetting(String path) async {
    // Reject unknown fields before any Host RPC, not after a capability
    // negotiation failure. Never permit free-form portable field access.
    if (!const <String>{
      'general.autoGitFetchEnabled',
      'general.autoGitFetchIntervalMinutes',
      'terminal.fontSize',
      'editor.autosaveEnabled',
      'editor.tabSize',
      'general.confirmProjectRemoval',
      'general.confirmWorkspaceRemoval',
      'general.autoArchiveWorkspacesAfterDays',
    }.contains(path)) {
      throw ArgumentError.value(path, 'path', 'MCP setting is not exposed');
    }
    if (_sharedDesktopAvailable && _sharedDesktopPaths.contains(path)) {
      final snapshot = _asMap(
        await client.runtimeRequest('desktopSettings.get'),
      );
      final value = _asMap(snapshot['values'])[path];
      if (value == null) {
        throw StateError('mcp_setting_authoritative_value_unavailable');
      }
      return value;
    }
    Object? value;
    if (const <String>{
      'general.confirmProjectRemoval',
      'general.confirmWorkspaceRemoval',
      'general.autoArchiveWorkspacesAfterDays',
    }.contains(path)) {
      final runtime = jsonMap(
        await client.runtimeRequest('runtimeSettings.get'),
      );
      value = runtime[path.split('.').last];
    } else {
      if (!await _supportsConfiguration()) {
        throw StateError('mcp_setting_authoritative_source_unavailable');
      }
      final portable = jsonMap(
        await client.runtimeRequest('configuration.settings.get'),
      );
      final parts = path.split('.');
      if (parts.length != 2) {
        throw ArgumentError.value(path, 'path', 'MCP setting is not exposed');
      }
      value = jsonMap(portable[parts.first])[parts.last];
    }
    final valid = switch (path) {
      'general.autoGitFetchEnabled' ||
      'editor.autosaveEnabled' ||
      'general.confirmProjectRemoval' ||
      'general.confirmWorkspaceRemoval' => value is bool,
      'general.autoGitFetchIntervalMinutes' =>
        value is int && value >= 1 && value <= 60,
      'editor.tabSize' => value is int && value >= 1 && value <= 16,
      'general.autoArchiveWorkspacesAfterDays' =>
        value is int && value >= 0 && value <= 36500,
      'terminal.fontSize' =>
        value is num && value.isFinite && value >= 8 && value <= 48,
      _ => throw ArgumentError.value(
        path,
        'path',
        'MCP setting is not exposed',
      ),
    };
    if (!valid) {
      throw StateError('mcp_setting_authoritative_value_unavailable');
    }
    return value as Object;
  }

  @override
  Future<void> save(AleraSettings settings) async {
    await beforeAccess?.call();
    if (await _supportsConfiguration()) {
      // An unrelated Classic setting edit must never replay stale Terminal
      // size, Autosave or Tab Size over a newer GPUI CAS update.
      final current = settings.toPortableConfigurationMap();
      final patch = _changedPortableFields(
        _lastLoadedPortable,
        current,
        excludeShared: _sharedDesktopAvailable,
        excludeDictationPaths: {..._sharedDictationPaths, ..._sharedTerminalAppearancePaths},
      );
      if (patch.isNotEmpty) {
        await client.runtimeRequest('configuration.settings.update', {
          'settings': patch,
          'supportedKeyboardActionIds': KeyboardActionId.values
              .map((id) => id.name)
              .toList(),
        });
      }
    }
    // Runtime Host accepts partial updates. Sending the old full snapshot
    // would resurrect a deleted default profile or undo a safety change
    // made from GPUI while Classic remained open.
    final runtimeNow = settings.toRuntimeOperationalMap();
    final changedRuntime = _changedRuntimeFields(
      _lastLoadedRuntime,
      runtimeNow,
      excludeShared: _sharedDesktopAvailable,
    );
    if (changedRuntime.isNotEmpty) {
      await client.runtimeRequest('runtimeSettings.update', changedRuntime);
    }
    await legacyRepository.save(settings);
    await _publishAgentExecutablePaths(settings);
    _lastLoadedPortable = settings.toPortableConfigurationMap();
    _lastLoadedRuntime = runtimeNow;
  }

  /// Keep Classic's existing local ownership. The Host gets only the
  /// validated path map for its Agent chooser, never a portable settings field.
  Future<void> _publishAgentExecutablePaths(
    AleraSettings settings, {
    bool force = false,
  }) async {
    final paths = settings.agents.agentExecutablePaths;
    final encoded = jsonEncode(paths);
    if (!force && encoded == _publishedAgentExecutablePaths) return;
    final capabilityClient = client;
    if (capabilityClient is! RuntimeHostCapabilityClient) return;
    try {
      if (!await (capabilityClient as RuntimeHostCapabilityClient)
          .supportsRuntimeCapability('desktopAgentExecutablesV1')) {
        return;
      }
      final reply = _asMap(
        await client.runtimeRequest('desktopAgentExecutables.publish', {
          'edition': 'classic',
          'paths': paths,
        }),
      );
      if (reply['published'] == true && reply['count'] == paths.length) {
        _publishedAgentExecutablePaths = encoded;
      }
    } catch (_) {
      // Older/offline Hosts do not prevent local Settings from working.
      // The next load or save attempts publication again.
    }
  }

  Future<bool> _supportsConfiguration() async {
    final capabilityClient = client;
    return capabilityClient is RuntimeHostCapabilityClient &&
        await (capabilityClient as RuntimeHostCapabilityClient)
            .supportsRuntimeCapability('configurationSyncV1');
  }
}

// Only existing portable preferences. Consent, model files, endpoint and
// credential settings remain outside this reviewed shared projection.
const _dictationSharedPaths = <String>[
  'aiDictation.enabled',
  'aiDictation.transcriptionEngine',
  'aiDictation.language',
  'aiDictation.rewriteMode',
  'aiDictation.timeoutSeconds',
  'aiDictation.localModelId',
];

const _terminalAppearanceSharedPaths = <String>[
  'terminal.fontWeight',
  'terminal.cursorOpacity',
  'terminal.paddingX',
  'terminal.paddingY',
  'terminal.showComposerByDefault',
  'terminal.toolbarCorner',
  'terminal.wordSeparators',
  'terminal.colorOverrides',
  'terminal.loginShell',
  'terminal.hostScrollbackBytes',
  'terminal.outputRefreshFps',
  'terminal.bufferBudgetMegabytes',
  'terminal.hostEmptyShutdownDelaySeconds',
  'terminal.hostDetachedSessionShutdownDelaySeconds',
];

const _sharedDesktopPaths = <String>[
  'general.language',
  'general.autoGitFetchEnabled',
  'general.autoGitFetchIntervalMinutes',
  'terminal.fontSize',
  'editor.autosaveEnabled',
  'editor.tabSize',
  'editor.twoRowTabs',
  'editor.externalEditor',
  'general.confirmProjectRemoval',
  'general.confirmWorkspaceRemoval',
  'general.autoArchiveWorkspacesAfterDays',
  'agents.defaultAgentProfileId',
  'agents.builtinMcpEnabled',
  'general.showTrayIcon',
  'general.showDockBadge',
  'general.showTrayBadge',
  'terminal.fontFamily',
  'terminal.lineHeight',
  'terminal.cursorShape',
  'terminal.cursorBlink',
  'terminal.themeName',
  'terminal.backgroundOpacity',
  'terminal.tuiScrollSensitivity',
  'terminal.clipboardOnSelect',
  'editor.themeName',
  'editor.autosaveDelaySeconds',
  'agents.agentStatusNotificationsEnabled',
  'agents.agentStatusFinishedNotificationsEnabled',
  'agents.showTabTitlesInSidebar',
  'agents.showTaskSummariesInSidebar',
  'editor.quickOpenExcludedDirectories',
  'agents.quotaUnpinnedKeys',
];

Object? _sharedDesktopValue(
  AleraSettings settings,
  String path,
) => switch (path) {
  'general.language' => settings.general.language.name,
  'general.autoGitFetchEnabled' => settings.general.autoGitFetchEnabled,
  'general.autoGitFetchIntervalMinutes' =>
    settings.general.autoGitFetchIntervalMinutes,
  'terminal.fontSize' => settings.terminal.fontSize,
  'editor.autosaveEnabled' => settings.editor.autosaveEnabled,
  'editor.tabSize' => settings.editor.tabSize,
  'editor.twoRowTabs' => settings.editor.twoRowTabs,
  'editor.externalEditor' => settings.editor.externalEditor.name,
  'general.confirmProjectRemoval' => settings.general.confirmProjectRemoval,
  'general.confirmWorkspaceRemoval' => settings.general.confirmWorkspaceRemoval,
  'general.autoArchiveWorkspacesAfterDays' =>
    settings.general.autoArchiveWorkspacesAfterDays,
  'agents.defaultAgentProfileId' => settings.agents.defaultAgentProfileId,
  'agents.builtinMcpEnabled' => settings.agents.builtinMcpEnabled,
  'general.showTrayIcon' => settings.general.showTrayIcon,
  'general.showDockBadge' => settings.general.showDockBadge,
  'general.showTrayBadge' => settings.general.showTrayBadge,
  'terminal.fontFamily' => settings.terminal.fontFamily,
  'terminal.fontWeight' => settings.terminal.fontWeight,
  'terminal.cursorOpacity' => settings.terminal.cursorOpacity,
  'terminal.paddingX' => settings.terminal.paddingX,
  'terminal.paddingY' => settings.terminal.paddingY,
  'terminal.showComposerByDefault' => settings.terminal.showComposerByDefault,
  'terminal.toolbarCorner' => settings.terminal.toolbarCorner.name,
  'terminal.wordSeparators' => settings.terminal.wordSeparators,
  'terminal.colorOverrides' => <String,Object?>{
    'foreground': normalizeTerminalHexColor(settings.terminal.colorOverrides.foreground),
    'background': normalizeTerminalHexColor(settings.terminal.colorOverrides.background),
    'cursor': normalizeTerminalHexColor(settings.terminal.colorOverrides.cursor),
    'selection': normalizeTerminalHexColor(settings.terminal.colorOverrides.selection),
  },
  'terminal.loginShell' => settings.terminal.loginShell,
  'terminal.hostScrollbackBytes' => settings.terminal.hostScrollbackBytes,
  'terminal.outputRefreshFps' => settings.terminal.outputRefreshFps,
  'terminal.bufferBudgetMegabytes' => settings.terminal.bufferBudgetMegabytes,
  'terminal.hostEmptyShutdownDelaySeconds' => settings.terminal.hostEmptyShutdownDelaySeconds,
  'terminal.hostDetachedSessionShutdownDelaySeconds' => settings.terminal.hostDetachedSessionShutdownDelaySeconds,
  'terminal.lineHeight' => settings.terminal.lineHeight,
  'terminal.cursorShape' => settings.terminal.cursorShape.name,
  'terminal.cursorBlink' => settings.terminal.cursorBlink,
  'terminal.themeName' => settings.terminal.themeName,
  'terminal.backgroundOpacity' => settings.terminal.backgroundOpacity,
  'terminal.tuiScrollSensitivity' => settings.terminal.tuiScrollSensitivity,
  'terminal.clipboardOnSelect' => settings.terminal.clipboardOnSelect,
  'editor.themeName' => settings.editor.themeName,
  'editor.autosaveDelaySeconds' => settings.editor.autosaveDelaySeconds,
  'agents.agentStatusNotificationsEnabled' =>
    settings.agents.agentStatusNotificationsEnabled,
  'agents.agentStatusFinishedNotificationsEnabled' =>
    settings.agents.agentStatusFinishedNotificationsEnabled,
  'agents.showTabTitlesInSidebar' => settings.agents.showTabTitlesInSidebar,
  'agents.showTaskSummariesInSidebar' =>
    settings.agents.showTaskSummariesInSidebar,
  'editor.quickOpenExcludedDirectories' =>
    settings.editor.quickOpenExcludedDirectories,
  'agents.quotaUnpinnedKeys' =>
    settings.agents.quotas.forHost('local').unpinnedQuotaKeys,
  'aiDictation.enabled' => settings.aiDictation.enabled,
  'aiDictation.transcriptionEngine' =>
    settings.aiDictation.transcriptionEngine.name,
  'aiDictation.language' => settings.aiDictation.language,
  'aiDictation.rewriteMode' => settings.aiDictation.rewriteMode.name,
  'aiDictation.timeoutSeconds' => settings.aiDictation.timeoutSeconds,
  'aiDictation.localModelId' => AiDictationModelStore.modelForId(
    settings.aiDictation.localModelId,
  ),
  _ => throw ArgumentError.value(path, 'path', 'Unsupported desktop setting'),
};

/// Host settings writes are also partial, so Classic never resends a stale
/// safety switch, default Agent Profile, quota or AI setting from another
/// window merely because a different preference was edited.
Map<String, Object?> _changedRuntimeFields(
  Map<String, Object?>? before,
  Map<String, Object?> current, {
  required bool excludeShared,
}) {
  const shared = <String>{
    'confirmProjectRemoval',
    'confirmWorkspaceRemoval',
    'autoArchiveWorkspacesAfterDays',
    'defaultAgentProfileId',
  };
  return {
    for (final entry in current.entries)
      if ((!excludeShared || !shared.contains(entry.key)) &&
          (before == null ||
              !before.containsKey(entry.key) ||
              jsonEncode(before[entry.key]) != jsonEncode(entry.value)))
        entry.key: entry.value,
  };
}

/// Preserve all unknown/future portable keys. A settings save writes only
/// fields changed in this Classic process, not GPUI's newer field values.
Map<String, Object?> _changedPortableFields(
  Map<String, Object?>? before,
  Map<String, Object?> current, {
  required bool excludeShared,
  Set<String> excludeDictationPaths = const {},
}) {
  final result = <String, Object?>{};
  for (final section in current.entries) {
    final earlier = _asMap(before?[section.key]);
    final changed = <String, Object?>{};
    for (final field in _asMap(section.value).entries) {
      final path = '${section.key}.${field.key}';
      if (excludeDictationPaths.contains(path)) continue;
      if (excludeShared &&
          const {
            'terminal.fontSize',
            'editor.autosaveEnabled',
            'editor.tabSize',
            'general.confirmProjectRemoval',
            'general.confirmWorkspaceRemoval',
            'general.autoArchiveWorkspacesAfterDays',
            'agents.defaultAgentProfileId',
            'general.showTrayIcon',
            'general.showDockBadge',
            'general.showTrayBadge',
            'terminal.fontFamily',
            'terminal.lineHeight',
            'terminal.cursorShape',
            'terminal.cursorBlink',
            'terminal.themeName',
            'terminal.backgroundOpacity',
            'terminal.tuiScrollSensitivity',
            'terminal.clipboardOnSelect',
            'editor.themeName',
            'editor.autosaveDelaySeconds',
            'agents.agentStatusNotificationsEnabled',
            'agents.agentStatusFinishedNotificationsEnabled',
            'agents.showTabTitlesInSidebar',
            'agents.showTaskSummariesInSidebar',
            'editor.quickOpenExcludedDirectories',
          }.contains(path)) {
        continue;
      }
      if (before == null ||
          !earlier.containsKey(field.key) ||
          jsonEncode(earlier[field.key]) != jsonEncode(field.value)) {
        changed[field.key] = field.value;
      }
    }
    if (changed.isNotEmpty) result[section.key] = changed;
  }
  return result;
}

/// Apply the Host's reviewed non-secret settings projection to the existing
/// Classic model. Unshared local Drift preferences stay intact.
AleraSettings _applySharedDesktopValues(
  AleraSettings current,
  Map<String, Object?> values,
) {
  final rawLanguage = values['general.language'];
  final language = rawLanguage is String
      ? AppLanguage.values.firstWhere(
          (item) => item.name == rawLanguage,
          orElse: () => current.general.language,
        )
      : current.general.language;
  final fetchInterval = values['general.autoGitFetchIntervalMinutes'];
  final archiveDays = values['general.autoArchiveWorkspacesAfterDays'];
  final fontSize = values['terminal.fontSize'];
  final tabSize = values['editor.tabSize'];
  final lineHeight = values['terminal.lineHeight'];
  final fontWeight = values['terminal.fontWeight'];
  final cursorOpacity = values['terminal.cursorOpacity'];
  final paddingX = values['terminal.paddingX'];
  final paddingY = values['terminal.paddingY'];
  final backgroundOpacity = values['terminal.backgroundOpacity'];
  final scrollSensitivity = values['terminal.tuiScrollSensitivity'];
  final autosaveDelay = values['editor.autosaveDelaySeconds'];
  final excludedDirs = values['editor.quickOpenExcludedDirectories'];
  final externalEditor = values['editor.externalEditor'];
  final cursorShape = values['terminal.cursorShape'];
  final quotaPins = values['agents.quotaUnpinnedKeys'];
  final dictation = current.aiDictation.toMap();
  for (final path in _dictationSharedPaths) {
    if (values.containsKey(path)) {
      dictation[path.split('.').last] = values[path];
    }
  }
  return current.copyWith(
    aiDictation: AiDictationSettings.fromJson(dictation),
    general: current.general.copyWith(
      language: language,
      autoGitFetchEnabled: values['general.autoGitFetchEnabled'] is bool
          ? values['general.autoGitFetchEnabled'] as bool
          : current.general.autoGitFetchEnabled,
      autoGitFetchIntervalMinutes:
          fetchInterval is int && fetchInterval >= 1 && fetchInterval <= 60
          ? fetchInterval
          : current.general.autoGitFetchIntervalMinutes,
      confirmProjectRemoval: values['general.confirmProjectRemoval'] is bool
          ? values['general.confirmProjectRemoval'] as bool
          : current.general.confirmProjectRemoval,
      confirmWorkspaceRemoval: values['general.confirmWorkspaceRemoval'] is bool
          ? values['general.confirmWorkspaceRemoval'] as bool
          : current.general.confirmWorkspaceRemoval,
      autoArchiveWorkspacesAfterDays:
          archiveDays is int && archiveDays >= 0 && archiveDays <= 36500
          ? archiveDays
          : current.general.autoArchiveWorkspacesAfterDays,
      showTrayIcon: values['general.showTrayIcon'] is bool
          ? values['general.showTrayIcon'] as bool
          : current.general.showTrayIcon,
      showDockBadge: values['general.showDockBadge'] is bool
          ? values['general.showDockBadge'] as bool
          : current.general.showDockBadge,
      showTrayBadge: values['general.showTrayBadge'] is bool
          ? values['general.showTrayBadge'] as bool
          : current.general.showTrayBadge,
    ),
    terminal: current.terminal.copyWith(
      fontSize: fontSize is num && fontSize >= 8 && fontSize <= 48
          ? fontSize.toDouble()
          : current.terminal.fontSize,
      fontFamily: values['terminal.fontFamily'] is String
          ? values['terminal.fontFamily'] as String
          : current.terminal.fontFamily,
      fontWeight: fontWeight is int && fontWeight >= 100 && fontWeight <= 900
          ? fontWeight : current.terminal.fontWeight,
      cursorOpacity: cursorOpacity is num && cursorOpacity >= 0 && cursorOpacity <= 1
          ? cursorOpacity.toDouble() : current.terminal.cursorOpacity,
      paddingX: paddingX is num && paddingX >= 0 && paddingX <= 64
          ? paddingX.toDouble() : current.terminal.paddingX,
      paddingY: paddingY is num && paddingY >= 0 && paddingY <= 64
          ? paddingY.toDouble() : current.terminal.paddingY,
      showComposerByDefault: values['terminal.showComposerByDefault'] is bool
          ? values['terminal.showComposerByDefault'] as bool
          : current.terminal.showComposerByDefault,
      toolbarCorner: values['terminal.toolbarCorner'] is String
          ? TerminalToolbarCorner.values.firstWhere(
              (item) => item.name == values['terminal.toolbarCorner'],
              orElse: () => current.terminal.toolbarCorner,
            )
          : current.terminal.toolbarCorner,
      wordSeparators: values.containsKey('terminal.wordSeparators') &&
              (values['terminal.wordSeparators'] == null ||
               values['terminal.wordSeparators'] is String)
          ? values['terminal.wordSeparators'] as String?
          : current.terminal.wordSeparators,
      colorOverrides: values['terminal.colorOverrides'] is Map
          ? TerminalColorOverrides.fromJson(_asMap(values['terminal.colorOverrides']))
          : current.terminal.colorOverrides,
      loginShell: values.containsKey('terminal.loginShell') &&
              (values['terminal.loginShell'] == null ||
               values['terminal.loginShell'] is bool)
          ? values['terminal.loginShell'] as bool?
          : current.terminal.loginShell,
      hostScrollbackBytes: values['terminal.hostScrollbackBytes'] is int
          ? (values['terminal.hostScrollbackBytes'] as int).clamp(1000000,256000000).toInt()
          : current.terminal.hostScrollbackBytes,
      outputRefreshFps: values['terminal.outputRefreshFps'] is int
          ? (values['terminal.outputRefreshFps'] as int).clamp(5,120).toInt()
          : current.terminal.outputRefreshFps,
      bufferBudgetMegabytes: values['terminal.bufferBudgetMegabytes'] is int
          ? (values['terminal.bufferBudgetMegabytes'] as int).clamp(0,4096).toInt()
          : current.terminal.bufferBudgetMegabytes,
      hostEmptyShutdownDelaySeconds: values['terminal.hostEmptyShutdownDelaySeconds'] is int
          ? (values['terminal.hostEmptyShutdownDelaySeconds'] as int).clamp(5,3600).toInt()
          : current.terminal.hostEmptyShutdownDelaySeconds,
      hostDetachedSessionShutdownDelaySeconds: values['terminal.hostDetachedSessionShutdownDelaySeconds'] is int
          ? (values['terminal.hostDetachedSessionShutdownDelaySeconds'] as int).clamp(5,86400).toInt()
          : current.terminal.hostDetachedSessionShutdownDelaySeconds,
      lineHeight: lineHeight is num && lineHeight >= 0.8 && lineHeight <= 2.4
          ? lineHeight.toDouble()
          : current.terminal.lineHeight,
      cursorShape: cursorShape is String
          ? TerminalCursorShape.values.firstWhere(
              (item) => item.name == cursorShape,
              orElse: () => current.terminal.cursorShape,
            )
          : current.terminal.cursorShape,
      cursorBlink: values['terminal.cursorBlink'] is bool
          ? values['terminal.cursorBlink'] as bool
          : current.terminal.cursorBlink,
      themeName: values['terminal.themeName'] is String
          ? values['terminal.themeName'] as String
          : current.terminal.themeName,
      backgroundOpacity:
          backgroundOpacity is num &&
              backgroundOpacity >= 0 &&
              backgroundOpacity <= 1
          ? backgroundOpacity.toDouble()
          : current.terminal.backgroundOpacity,
      tuiScrollSensitivity:
          scrollSensitivity is int &&
              scrollSensitivity >= 1 &&
              scrollSensitivity <= 10
          ? scrollSensitivity
          : current.terminal.tuiScrollSensitivity,
      clipboardOnSelect: values['terminal.clipboardOnSelect'] is bool
          ? values['terminal.clipboardOnSelect'] as bool
          : current.terminal.clipboardOnSelect,
    ),
    editor: current.editor.copyWith(
      externalEditor: externalEditor is String
          ? ExternalEditorKind.values.firstWhere(
              (item) => item.name == externalEditor,
              orElse: () => current.editor.externalEditor,
            )
          : current.editor.externalEditor,
      twoRowTabs: values['editor.twoRowTabs'] is bool
          ? values['editor.twoRowTabs'] as bool
          : current.editor.twoRowTabs,
      autosaveEnabled: values['editor.autosaveEnabled'] is bool
          ? values['editor.autosaveEnabled'] as bool
          : current.editor.autosaveEnabled,
      tabSize: tabSize is int && tabSize >= 1 && tabSize <= 16
          ? tabSize
          : current.editor.tabSize,
      themeName: values['editor.themeName'] is String
          ? values['editor.themeName'] as String
          : current.editor.themeName,
      autosaveDelaySeconds:
          autosaveDelay is int && autosaveDelay >= 1 && autosaveDelay <= 60
          ? autosaveDelay
          : current.editor.autosaveDelaySeconds,
      quickOpenExcludedDirectories:
          excludedDirs is List && excludedDirs.every((item) => item is String)
          ? List<String>.from(excludedDirs)
          : current.editor.quickOpenExcludedDirectories,
    ),
    agents: current.agents
        .copyWith(
          agentStatusNotificationsEnabled:
              values['agents.agentStatusNotificationsEnabled'] is bool
              ? values['agents.agentStatusNotificationsEnabled'] as bool
              : current.agents.agentStatusNotificationsEnabled,
          agentStatusFinishedNotificationsEnabled:
              values['agents.agentStatusFinishedNotificationsEnabled'] is bool
              ? values['agents.agentStatusFinishedNotificationsEnabled'] as bool
              : current.agents.agentStatusFinishedNotificationsEnabled,
          showTabTitlesInSidebar:
              values['agents.showTabTitlesInSidebar'] is bool
              ? values['agents.showTabTitlesInSidebar'] as bool
              : current.agents.showTabTitlesInSidebar,
          builtinMcpEnabled: values['agents.builtinMcpEnabled'] is bool
              ? values['agents.builtinMcpEnabled'] as bool
              : null,
          showTaskSummariesInSidebar:
              values['agents.showTaskSummariesInSidebar'] is bool
              ? values['agents.showTaskSummariesInSidebar'] as bool
              : current.agents.showTaskSummariesInSidebar,
        )
        .copyWith(
          defaultAgentProfileId:
              values.containsKey('agents.defaultAgentProfileId')
              ? _optionalRuntimeString(values['agents.defaultAgentProfileId'])
              : current.agents.defaultAgentProfileId,
        )
        .copyWith(
          quotas:
              quotaPins is List && quotaPins.every((entry) => entry is String)
              ? current.agents.quotas.withHost(
                  'local',
                  current.agents.quotas
                      .forHost('local')
                      .copyWith(
                        unpinnedQuotaKeys: List<String>.from(quotaPins),
                      ),
                )
              : current.agents.quotas,
        ),
  );
}

Map<String, Object?> _asMap(Object? value) {
  if (value is Map<String, Object?>) {
    return value;
  }
  if (value is Map) {
    return Map<String, Object?>.from(value);
  }
  return const <String, Object?>{};
}

String? _optionalRuntimeString(Object? value) {
  if (value is String) {
    final trimmed = value.trim();
    if (trimmed.isNotEmpty) {
      return trimmed;
    }
  }
  return null;
}
