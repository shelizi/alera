import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/agent_status/infra/agent_hook_endpoint_file.dart';
import 'package:alera/src/features/agent_status/infra/managed_agent_hook_installer.dart';
import 'package:alera/src/shared/infra/files/posix_file_mode.dart';
import 'package:crypto/crypto.dart';
import 'package:meta/meta.dart';
import 'package:path/path.dart' as p;

part 'codex_runtime_config_sync.dart';
part 'codex_runtime_hook_planning.dart';
part 'codex_runtime_io.dart';
part 'codex_runtime_hook_config.dart';
part 'codex_runtime_trust_hash.dart';
part 'codex_runtime_text_files.dart';
part 'codex_runtime_toml.dart';

final class CodexRuntimeHomeService({
  String? homeDirectory,
  ManagedAgentHookPlatform? platform,
  Map<String, String>? environment,
}) {
  this
    : _homeDirectory = homeDirectory ?? _resolveHome(environment),
      _codexHomePath = _resolveCodexHome(
        homeDirectory ?? _resolveHome(environment),
        environment,
      ),
      _platform =
          platform ??
          (Platform.isWindows
              ? ManagedAgentHookPlatform.windows
              : ManagedAgentHookPlatform.posix);

  final String _homeDirectory;
  final String _codexHomePath;
  final ManagedAgentHookPlatform _platform;

  Future<ManagedAgentHookInstallStatus> status({
    bool hostManaged = false,
  }) async {
    final descriptor = _descriptor();
    final scriptPath = hostManaged
        ? p.join(
            p.dirname(descriptor.scriptPath),
            'alera-runtime-agent-hook.${_platform == ManagedAgentHookPlatform.windows ? 'cmd' : 'sh'}',
          )
        : descriptor.scriptPath;
    final config = _readJsonObject(descriptor.configPath);
    if (config == null) {
      return ManagedAgentHookInstallStatus(
        agentType: .codex,
        state: .error,
        configPath: descriptor.configPath,
        managedHooksPresent: false,
        detail: 'Could not parse Codex runtime hooks.json.',
      );
    }

    final trustEntries = _readHookTrustEntries(descriptor.tomlPath);
    final hooks = _hooksMap(config);
    var presentCount = 0;
    final missing = <String>[];
    final trustMissing = <String>[];
    final disabled = <String>[];
    for (final eventName in _codexEvents) {
      final command = hostManaged && _platform == ManagedAgentHookPlatform.posix
          ? "ALERA_AGENT_TYPE='codex' ALERA_AGENT_HOOK_EVENT=${_shQuote(eventName)} /bin/sh ${_shQuote(scriptPath)}"
          : _managedCommand(scriptPath, eventName);
      final definitions = _definitionsFromValue(hooks[eventName]);
      var foundGroupIndex = -1;
      var foundHandlerIndex = -1;
      for (var groupIndex = 0; groupIndex < definitions.length; groupIndex++) {
        final definition = definitions[groupIndex];
        final handlers = _hookHandlers(definition);
        for (
          var handlerIndex = 0;
          handlerIndex < handlers.length;
          handlerIndex++
        ) {
          if (handlers[handlerIndex]['command'] == command) {
            foundGroupIndex = groupIndex;
            foundHandlerIndex = handlerIndex;
          }
        }
      }
      if (foundGroupIndex < 0) {
        missing.add(eventName);
        continue;
      }
      presentCount += 1;
      final trustEntry = _CodexHookTrustEntry(
        sourcePath: descriptor.configPath,
        eventLabel: _codexEventLabel(eventName),
        groupIndex: foundGroupIndex,
        handlerIndex: foundHandlerIndex,
        command: command,
      );
      final state = trustEntries[_computeTrustKey(trustEntry)];
      if (state?.trustedHash != _computeTrustedHash(trustEntry)) {
        trustMissing.add(eventName);
      } else if (state?.enabled == false) {
        disabled.add(eventName);
      }
    }

    if (presentCount == 0) {
      return ManagedAgentHookInstallStatus(
        agentType: .codex,
        state: hostManaged ? .partial : .notInstalled,
        configPath: descriptor.configPath,
        managedHooksPresent: false,
        detail: hostManaged
            ? 'Waiting for the Rust Host to reconcile Codex native hooks.'
            : null,
      );
    }
    if (missing.isEmpty &&
        trustMissing.isEmpty &&
        disabled.isEmpty &&
        (!hostManaged || File(scriptPath).existsSync())) {
      return ManagedAgentHookInstallStatus(
        agentType: .codex,
        state: .installed,
        configPath: descriptor.configPath,
        managedHooksPresent: true,
      );
    }
    final details = <String>[
      if (hostManaged && !File(scriptPath).existsSync())
        'Rust Host managed hook script is missing.',
      if (missing.isNotEmpty)
        'Managed hook missing for events: ${missing.join(', ')}.',
      if (trustMissing.isNotEmpty)
        'Trust entry missing for events: ${trustMissing.join(', ')}.',
      if (disabled.isNotEmpty)
        'Managed hook disabled for events: ${disabled.join(', ')}.',
    ];
    return ManagedAgentHookInstallStatus(
      agentType: .codex,
      state: .partial,
      configPath: descriptor.configPath,
      managedHooksPresent: true,
      detail: details.join(' '),
    );
  }

  Future<ManagedAgentHookInstallStatus> install() async {
    Directory(_codexHomePath).createSync(recursive: true);
    final descriptor = _descriptor();
    final runtimeConfig = _readJsonObject(descriptor.configPath);
    if (runtimeConfig == null) {
      return ManagedAgentHookInstallStatus(
        agentType: .codex,
        state: .error,
        configPath: descriptor.configPath,
        managedHooksPresent: false,
        detail: 'Could not parse Codex runtime hooks.json.',
      );
    }

    final plan = _inPlaceHookPlan(runtimeConfig, descriptor);
    final nextHooks = plan.hooks;
    final trustEntries = <_CodexHookTrustEntry>[
      for (final mirrored in plan.trustEntries) mirrored.entry,
    ];
    final previousManagedTrustEntries = _collectManagedTrustEntriesFromHooks(
      descriptor.configPath,
      _hooksMap(runtimeConfig),
      descriptor.managedScriptFileNames,
    );
    for (final eventName in _codexEvents) {
      final command = _managedCommand(descriptor.scriptPath, eventName);
      final current = _definitionsFromValue(nextHooks[eventName]);
      final cleaned = _removeManagedCommands(
        current,
        descriptor.managedScriptFileNames,
      );
      final definition = <String, Object?>{
        'hooks': <Object?>[
          <String, Object?>{'type': 'command', 'command': command},
        ],
      };
      nextHooks[eventName] = <Object?>[...cleaned, definition];
      trustEntries.add(
        _CodexHookTrustEntry(
          sourcePath: descriptor.configPath,
          eventLabel: _codexEventLabel(eventName),
          groupIndex: cleaned.length,
          handlerIndex: 0,
          command: command,
        ),
      );
    }

    runtimeConfig['hooks'] = nextHooks;
    _writeManagedScript(descriptor.scriptPath, _managedScript());
    _writeJsonObject(descriptor.configPath, runtimeConfig);
    final current = File(descriptor.tomlPath).existsSync()
        ? _readTextFile(descriptor.tomlPath)
        : '';
    final normalized = _ensureHooksFeatureEnabled(
      _normalizeDeprecatedHookFeatureFlag(current),
    );
    if (normalized != current) {
      _writeTextAtomically(descriptor.tomlPath, normalized);
    }
    _removeMatchingTrustEntries(
      descriptor.tomlPath,
      previousManagedTrustEntries
          .where(
            (previous) => !trustEntries.any(
              (next) => _computeTrustKey(previous) == _computeTrustKey(next),
            ),
          )
          .toList(growable: false),
    );
    _upsertHookTrustEntries(
      descriptor.tomlPath,
      trustEntries.map(
        (entry) => _MirroredRuntimeUserHookTrustEntry(entry, true),
      ),
    );
    // Repair approved user-hook trust indices.
    // Only entries with a previously trusted matching command hash are
    // restored; unknown hooks remain untrusted.
    _upsertHookTrustEntries(descriptor.tomlPath, plan.trustEntries);
    return status();
  }

  Future<ManagedAgentHookInstallStatus> remove() async {
    final descriptor = _descriptor();
    final config = _readJsonObject(descriptor.configPath);
    if (config == null) {
      return ManagedAgentHookInstallStatus(
        agentType: .codex,
        state: .error,
        configPath: descriptor.configPath,
        managedHooksPresent: false,
        detail: 'Could not parse Codex runtime hooks.json.',
      );
    }
    final hooks = _hooksMap(config);
    final trustEntries = <_CodexHookTrustEntry>[];
    var changed = false;
    for (final entry in hooks.entries.toList(growable: false)) {
      final definitions = _definitionsFromValue(entry.value);
      trustEntries.addAll(
        _collectManagedTrustEntries(
          sourcePath: descriptor.configPath,
          eventName: entry.key,
          definitions: definitions,
          managedScriptFileNames: descriptor.managedScriptFileNames,
        ),
      );
      final cleaned = _removeManagedCommands(
        definitions,
        descriptor.managedScriptFileNames,
      );
      if (jsonEncode(cleaned) != jsonEncode(definitions)) {
        changed = true;
      }
      if (cleaned.isEmpty) {
        hooks.remove(entry.key);
      } else {
        hooks[entry.key] = cleaned;
      }
    }
    if (changed) {
      config['hooks'] = hooks;
      _writeJsonObject(descriptor.configPath, config);
    }
    _removeMatchingTrustEntries(descriptor.tomlPath, trustEntries);
    return status();
  }

  _CodexRuntimeHookDescriptor _descriptor() {
    final extension = switch (_platform) {
      ManagedAgentHookPlatform.posix => 'sh',
      ManagedAgentHookPlatform.windows => 'cmd',
    };
    final scriptFileName = 'alera-codex-hook.$extension';
    return _CodexRuntimeHookDescriptor(
      configPath: p.join(_codexHomePath, 'hooks.json'),
      tomlPath: p.join(_codexHomePath, 'config.toml'),
      scriptPath: p.join(
        _homeDirectory,
        '.alera',
        'agent-hooks',
        scriptFileName,
      ),
      managedScriptFileNames: <String>{
        'alera-codex-hook.cmd',
        'alera-codex-hook.sh',
        'alera-runtime-agent-hook.cmd',
        'alera-runtime-agent-hook.sh',
      },
    );
  }
}

const List<String> _codexEvents = <String>[
  'SessionStart',
  'UserPromptSubmit',
  'PreToolUse',
  'PermissionRequest',
  'PostToolUse',
  'Stop',
  'Interrupt',
  'SessionEnd',
];

const Map<String, String> _codexEventLabels = <String, String>{
  'SessionStart': 'session_start',
  'UserPromptSubmit': 'user_prompt_submit',
  'PreToolUse': 'pre_tool_use',
  'PermissionRequest': 'permission_request',
  'PostToolUse': 'post_tool_use',
  'Stop': 'stop',
  'Interrupt': 'interrupt',
  'SessionEnd': 'session_end',
  'PreCompact': 'pre_compact',
  'PostCompact': 'post_compact',
};

String _codexEventLabel(String eventName) => _codexEventLabels[eventName]!;

final class const _CodexRuntimeHookDescriptor({
  required final String configPath,
  required final String tomlPath,
  required final String scriptPath,
  required final Set<String> managedScriptFileNames,
});

final class const _RuntimeHookPlan(
  final Map<String, Object?> hooks,
  final List<_MirroredRuntimeUserHookTrustEntry> trustEntries,
);

final class const _CodexHookTrustEntry({
  required final String sourcePath,
  required final String eventLabel,
  required final int groupIndex,
  required final int handlerIndex,
  required final String command,
  final int? timeoutSec,
  final bool? async,
  final String? matcher,
  final String? statusMessage,
});

final class const _CodexHookTrustState({
  final String? trustedHash,
  final bool? enabled,
});

final class const _ParsedTrustKey({
  required final String sourcePath,
  required final String eventLabel,
});

final class const _MirroredRuntimeUserHookTrustEntry(
  final _CodexHookTrustEntry entry,
  final bool enabled,
);
