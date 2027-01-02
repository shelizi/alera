import 'dart:convert';

import 'package:alera/src/features/agent_profiles/domain/agent_descriptor_registry.dart';
import 'package:alera/src/features/agent_profiles/domain/agent_descriptor_snapshot.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_grok_prompt_home.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/ai_assist/domain/listed_model.dart';

part 'grok_ai_assist.dart';
part 'fx_ai_assist.dart';
part 'vibe_ai_assist.dart';
part 'opencode_ai_assist.dart';
part 'claude_ai_assist.dart';
part 'codex_ai_assist.dart';
part 'copilot_ai_assist.dart';
part 'cursor_ai_assist.dart';
part 'ai_assist_model_labels.dart';
part 'ai_assist_output_capabilities.dart';

enum AiAssistDiffOnlyAccess { unsupported, toolFree, codexRestrictedFilesystem }

typedef AiAssistPromptFileEnvironmentPreparer =
    Future<Map<String, String>> Function({
      required String promptDirectoryPath,
      required Map<String, String> environment,
      required bool authenticationOnly,
    });

class const AiThinkingLevel({
  required final String id,
  required final String label,
});

class const AiAssistModel({
  required final String id,
  required final String label,
  final List<AiThinkingLevel> thinkingLevels = const <AiThinkingLevel>[],
  final String? defaultThinkingLevel,
}) {
  bool get supportsThinking => thinkingLevels.isNotEmpty;

  AiAssistDiscoveredModel toDiscovered() {
    return AiAssistDiscoveredModel(
      id: id,
      label: label,
      thinkingLevels: <AiAssistDiscoveredThinkingLevel>[
        for (final level in thinkingLevels)
          AiAssistDiscoveredThinkingLevel(id: level.id, label: level.label),
      ],
      defaultThinkingLevel: defaultThinkingLevel,
    );
  }
}

AiAssistModel modelFromDiscovered(AiAssistDiscoveredModel model) {
  return AiAssistModel(
    id: listedModelId(model.id),
    label: listedModelName(model.id) ?? model.label,
    thinkingLevels: <AiThinkingLevel>[
      for (final level in model.thinkingLevels)
        AiThinkingLevel(id: level.id, label: level.label),
    ],
    defaultThinkingLevel: model.defaultThinkingLevel,
  );
}

abstract interface class AiAssistCapability {
  AgentType get agentType;
  String get id;
  String get label;
  String get binary;
  AiPromptDelivery get promptDelivery;
  List<String>? get modelsCommand;
  List<AiAssistModel> Function(String stdout) get parseModels;
  List<AiAssistModel> get models;
  String? get defaultModelId;
  bool get modelCanInherit;
  AiNativeStructuredOutput get nativeStructuredOutput;
  bool get supportsRepositoryRead;
  bool get readOnlyGuarantee;
  AiAssistDiffOnlyAccess get diffOnlyAccess;
  List<String> get diffOnlyArgs;
  Map<String, String> Function(String modelId)?
  get environmentOverridesForModel;
  AiAssistPromptFileEnvironmentPreparer? get preparePromptFileEnvironment;
  int get maxPromptBytes;

  /// Neutralizes prompt syntax the CLI would expand on its own.
  String Function(String prompt)? get guardPrompt;

  /// Undoes [guardPrompt] where the model quoted the prompt back.
  String Function(String output)? get restoreOutput;
  List<String> Function({
    required String prompt,
    required String model,
    String? thinkingLevel,
    required int timeoutSeconds,
  })
  get buildArgs;
}

class const AiAssistCapabilitySpec({
  @override required final AgentType agentType,
  @override required final AiPromptDelivery promptDelivery,
  @override required final List<String>? modelsCommand,
  @override
  required final List<AiAssistModel> Function(String stdout) parseModels,
  @override required final List<AiAssistModel> models,
  @override required final String? defaultModelId,
  @override
  required final List<String> Function({
    required String prompt,
    required String model,
    String? thinkingLevel,
    required int timeoutSeconds,
  })
  buildArgs,
  @override final bool modelCanInherit = false,
  @override
  final AiNativeStructuredOutput nativeStructuredOutput =
      AiNativeStructuredOutput.none,
  @override final bool supportsRepositoryRead = false,
  @override final bool readOnlyGuarantee = false,
  @override
  final AiAssistDiffOnlyAccess diffOnlyAccess =
      AiAssistDiffOnlyAccess.unsupported,
  @override final List<String> diffOnlyArgs = const <String>[],
  @override
  final Map<String, String> Function(String modelId)?
  environmentOverridesForModel,
  @override
  final AiAssistPromptFileEnvironmentPreparer? preparePromptFileEnvironment,
  @override final int maxPromptBytes = 1024 * 1024,
  @override final String Function(String prompt)? guardPrompt,
  @override final String Function(String output)? restoreOutput,
}) implements AiAssistCapability {
  AgentDescriptorSnapshot get descriptor => agentDescriptorFor(agentType);

  @override
  String get id => descriptor.id;

  @override
  String get label => descriptor.displayName;

  @override
  String get binary => descriptor.defaultCommand;
}

const List<AiThinkingLevel> basicThinkingLevels = <AiThinkingLevel>[
  AiThinkingLevel(id: 'low', label: 'Low'),
  AiThinkingLevel(id: 'medium', label: 'Medium'),
  AiThinkingLevel(id: 'high', label: 'High'),
];

const List<AiThinkingLevel> openAiThinkingLevels = <AiThinkingLevel>[
  AiThinkingLevel(id: 'low', label: 'Low'),
  AiThinkingLevel(id: 'medium', label: 'Medium'),
  AiThinkingLevel(id: 'high', label: 'High'),
  AiThinkingLevel(id: 'xhigh', label: 'Extra High'),
];

const List<AiThinkingLevel> claudeThinkingLevels = <AiThinkingLevel>[
  AiThinkingLevel(id: 'low', label: 'Low'),
  AiThinkingLevel(id: 'medium', label: 'Medium'),
  AiThinkingLevel(id: 'high', label: 'High'),
  AiThinkingLevel(id: 'xhigh', label: 'Extra High'),
  AiThinkingLevel(id: 'max', label: 'Max'),
];

const List<AiThinkingLevel> onOffThinkingLevels = <AiThinkingLevel>[
  AiThinkingLevel(id: 'on', label: 'On'),
  AiThinkingLevel(id: 'off', label: 'Off'),
];

/// A capability already declares its agent type; derive lookup keys from the
/// registered specifications instead of maintaining duplicate enum branches.
final Map<AgentType, AiAssistCapability> aiAssistCapabilities =
    <AgentType, AiAssistCapability>{
      for (final capability in _registeredAiAssistCapabilities)
        capability.agentType: capability,
    };

final List<AiAssistCapability>
_registeredAiAssistCapabilities = <AiAssistCapability>[
  claudeAiAssistAgentSpec,
  codexAiAssistAgentSpec,
  copilotAiAssistAgentSpec,
  cursorAiAssistAgentSpec,
  AiAssistCapabilitySpec(
    agentType: .agy,
    promptDelivery: .stdin,
    modelsCommand: const <String>['models'],
    parseModels: parseAgyModels,
    models: const <AiAssistModel>[],
    defaultModelId: null,
    modelCanInherit: true,
    nativeStructuredOutput: .jsonSchemaArgument,
    buildArgs:
        ({
          required model,
          thinkingLevel,
          required prompt,
          required timeoutSeconds,
        }) => <String>[
          '--sandbox',
          '--print-timeout',
          '${timeoutSeconds}s',
          if (model.trim().isNotEmpty) ...<String>['--model', model],
        ],
  ),
  openCodeAiAssistSpec(agentType: .opencode),
  openCodeAiAssistSpec(agentType: .opencode2),
  AiAssistCapabilitySpec(
    agentType: .pi,
    promptDelivery: .stdin,
    modelsCommand: const <String>['--list-models'],
    parseModels: parsePiModels,
    models: const <AiAssistModel>[
      AiAssistModel(
        id: 'github-copilot/gpt-5.4-mini',
        label: 'GitHub Copilot GPT-5.4 Mini',
        thinkingLevels: openAiThinkingLevels,
        defaultThinkingLevel: 'low',
      ),
    ],
    defaultModelId: null,
    modelCanInherit: true,
    diffOnlyAccess: .toolFree,
    buildArgs:
        ({
          required model,
          thinkingLevel,
          required prompt,
          required timeoutSeconds,
        }) => <String>[
          '--print',
          '--no-session',
          '--no-tools',
          '--no-extensions',
          '--no-skills',
          '--no-context-files',
          '--mode',
          'text',
          if (model.trim().isNotEmpty) ...<String>['--model', model],
          if (thinkingLevel != null) ...<String>['--thinking', thinkingLevel],
        ],
  ),
  AiAssistCapabilitySpec(
    agentType: .amp,
    promptDelivery: .stdin,
    modelsCommand: null,
    parseModels: parseLineModels,
    models: const <AiAssistModel>[
      AiAssistModel(id: 'smart', label: 'Smart'),
      AiAssistModel(id: 'rush', label: 'Rush'),
      AiAssistModel(
        id: 'large',
        label: 'Large',
        thinkingLevels: basicThinkingLevels,
        defaultThinkingLevel: 'low',
      ),
      AiAssistModel(
        id: 'deep',
        label: 'Deep',
        thinkingLevels: basicThinkingLevels,
        defaultThinkingLevel: 'low',
      ),
    ],
    defaultModelId: 'smart',
    buildArgs:
        ({
          required model,
          thinkingLevel,
          required prompt,
          required timeoutSeconds,
        }) => <String>[
          '--execute',
          '--no-notifications',
          '--no-ide',
          '--no-jetbrains',
          '--mode',
          model,
          if (thinkingLevel != null) ...<String>['--effort', thinkingLevel],
        ],
  ),
  grokAiAssistAgentSpec,
  AiAssistCapabilitySpec(
    agentType: .devin,
    promptDelivery: .argv,
    modelsCommand: const <String>['models', 'list'],
    parseModels: parseDevinModels,
    models: const <AiAssistModel>[],
    defaultModelId: null,
    modelCanInherit: true,
    supportsRepositoryRead: true,
    buildArgs:
        ({
          required model,
          thinkingLevel,
          required prompt,
          required timeoutSeconds,
        }) => <String>[
          '--print',
          '--permission-mode',
          'auto',
          '--respect-workspace-trust',
          'false',
          if (model.trim().isNotEmpty) ...<String>['--model', model],
          prompt,
        ],
  ),
  fxAiAssistAgentSpec,
  vibeAiAssistAgentSpec,
];

AiAssistCapability? aiAssistCapabilityFor(AgentType? agentType) =>
    agentType == null ? null : aiAssistCapabilities[agentType];

List<AgentType> get selectableAiAssistAgentTypes =>
    aiAssistCapabilities.keys.toList(growable: false);

List<AiAssistModel> parseDevinModels(String stdout) {
  final models = <AiAssistModel>[];
  final seen = <String>{};
  final modelLine = RegExp(
    r'^\s{2}([A-Za-z0-9][A-Za-z0-9._-]*)\s{2,}(.+?)\s{2,}\[([^\]]*)',
  );
  for (final line in const LineSplitter().convert(stdout)) {
    final match = modelLine.firstMatch(line);
    if (match == null) continue;
    final id = match.group(1)!;
    if (!seen.add(id)) continue;
    final label = match.group(2)!.trim();
    final free = match.group(3)!.split(', ').contains('Free');
    models.add(AiAssistModel(id: id, label: free ? '$label (Free)' : label));
  }
  return models;
}

String? modelIdForAgentType(AiAssistSettings settings, AgentType agentType) {
  return settings.modelForType(agentType);
}

List<AiAssistModel> discoveredModelsForAgentType(
  AiAssistSettings settings,
  AgentType agentType,
) {
  return settings
      .discoveredModelsForType(agentType)
      .map(modelFromDiscovered)
      .toList(growable: false);
}

List<AiAssistModel> modelsForAgentType(
  AgentType agentType,
  AiAssistSettings settings,
) {
  final spec = aiAssistCapabilityFor(agentType);
  if (spec == null) {
    return const <AiAssistModel>[];
  }
  return _uniqueModels(<AiAssistModel>[
    if (spec.modelCanInherit)
      const AiAssistModel(id: '', label: 'Agent Default'),
    ...discoveredModelsForAgentType(settings, agentType),
    ...spec.models,
  ]);
}

String defaultModelIdForAgentType(
  AgentType agentType,
  AiAssistSettings settings,
) {
  final spec = aiAssistCapabilityFor(agentType);
  if (spec == null) {
    return 'custom';
  }
  // A discovered catalog is not an implicit replacement for the CLI default.
  if (!spec.modelCanInherit && spec.defaultModelId == null) {
    final discoveredDefault = settings.discoveredDefaultModelForType(agentType);
    if (discoveredDefault != null) {
      return discoveredDefault;
    }
  }
  return spec.defaultModelId ?? '';
}

AiAssistModel modelForAgentType(
  AgentType agentType,
  String? modelId, {
  List<AiAssistModel> extraModels = const <AiAssistModel>[],
}) {
  final spec = aiAssistCapabilityFor(agentType);
  if (spec == null) {
    return const AiAssistModel(id: 'custom', label: 'Custom');
  }
  final id = modelId?.trim().isNotEmpty == true
      ? listedModelId(modelId!)
      : spec.defaultModelId ?? '';
  if (id.isEmpty && spec.modelCanInherit) {
    return const AiAssistModel(id: '', label: 'Agent Default');
  }
  return <AiAssistModel>[...extraModels, ...spec.models].firstWhere(
    (model) => model.id == id,
    orElse: () => AiAssistModel(id: id, label: labelFromModelId(id)),
  );
}

List<AiAssistModel> parseLineModels(String stdout) {
  return _uniqueModels(
    stdout
        .split(RegExp(r'\r?\n'))
        .map((line) => line.trim())
        .where((line) => line.isNotEmpty)
        .map((line) => AiAssistModel(id: line, label: labelFromModelId(line)))
        .toList(growable: false),
  );
}

List<AiAssistModel> parseAgyModels(String stdout) {
  return _uniqueModels(
    stdout
        .split(RegExp(r'\r?\n'))
        .map((line) => line.trim())
        .map((line) => line.replaceFirst(RegExp(r'^[*-]\s+'), ''))
        .where(
          (line) =>
              line.isNotEmpty &&
              !RegExp(
                r'^(?:fetching )?available model',
                caseSensitive: false,
              ).hasMatch(line),
        )
        .map((line) {
          final id = listedModelId(line);
          return AiAssistModel(
            id: id,
            label: listedModelName(line) ?? labelFromAgyModelId(id),
          );
        })
        .toList(growable: false),
  );
}

List<AiAssistModel> parseCursorModels(String stdout) {
  return _uniqueModels(
    stdout
        .split(RegExp(r'\r?\n'))
        .map((line) => RegExp(r'^([^\s]+)\s+-\s+(.+)$').firstMatch(line.trim()))
        .whereType<RegExpMatch>()
        .map(
          (match) => AiAssistModel(
            id: match.group(1)!,
            label: match
                .group(2)!
                .replaceFirst(
                  RegExp(r'\s+\((?:default|current)\)$', caseSensitive: false),
                  '',
                ),
          ),
        )
        .toList(growable: false),
  );
}

List<AiAssistModel> parseCodexModels(String stdout) {
  try {
    final decoded = jsonDecode(stdout);
    if (decoded is! Map) {
      return const <AiAssistModel>[];
    }
    final models = decoded['models'];
    if (models is! List) {
      return const <AiAssistModel>[];
    }
    return _uniqueModels(
      models
          .whereType<Map>()
          .map((item) {
            final slug = item['slug'];
            final label = item['display_name'];
            return slug is String && label is String
                ? AiAssistModel(
                    id: slug,
                    label: label,
                    thinkingLevels: openAiThinkingLevels,
                    defaultThinkingLevel:
                        item['default_reasoning_level'] is String
                        ? item['default_reasoning_level'] as String
                        : 'low',
                  )
                : null;
          })
          .whereType<AiAssistModel>()
          .toList(growable: false),
    );
  } catch (_) {
    return const <AiAssistModel>[];
  }
}

List<AiAssistModel> parsePiModels(String stdout) {
  final idPart = RegExp(r'^[A-Za-z0-9][A-Za-z0-9._:/-]*$');
  final tokenCount = RegExp(r'^\d+(?:\.\d+)?[KkMm]?$');
  return _uniqueModels(
    stdout
        .split(RegExp(r'\r?\n'))
        .map((line) => line.trim().split(RegExp(r'\s+')))
        .where(
          (parts) =>
              parts.length >= 6 &&
              idPart.hasMatch(parts[0]) &&
              idPart.hasMatch(parts[1]) &&
              tokenCount.hasMatch(parts[2]) &&
              tokenCount.hasMatch(parts[3]) &&
              const {'yes', 'no'}.contains(parts[4].toLowerCase()) &&
              const {'yes', 'no'}.contains(parts[5].toLowerCase()),
        )
        .map((parts) {
          final id = '${parts[0]}/${parts[1]}';
          return AiAssistModel(id: id, label: labelFromModelId(id));
        })
        .toList(growable: false),
  );
}

List<AiAssistModel> _uniqueModels(List<AiAssistModel> models) {
  final seen = <String>{};
  return models.where((model) => seen.add(model.id)).toList(growable: false);
}
