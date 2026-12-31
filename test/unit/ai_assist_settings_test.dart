import 'package:alera/src/features/agent_profiles/domain/agent_descriptor_registry.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_registry.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('Agent work report is opt-in and keeps its own model override', () {
    expect(AiAssistSettings.fromJson(<String, Object?>{}).autoSummarizeAgentReports, isFalse);
    final settings = AiAssistSettings.defaults.copyWith(
      autoSummarizeAgentReports: true,
      promptSettingsByOperation: <AiAssistOperation, AiAssistPromptSettings>{
        AiAssistOperation.agentWorkReport: const AiAssistPromptSettings(agent: 'claude', model: 'haiku'),
      },
    );
    final decoded = AiAssistSettings.fromJson(settings.toMap());
    expect(decoded.autoSummarizeAgentReports, isTrue);
    expect(decoded.agentTypeFor(AiAssistOperation.agentWorkReport), AgentType.claude);
    expect(decoded.modelForOperation(AiAssistOperation.agentWorkReport), 'haiku');
    expect(decoded.agentTypeFor(AiAssistOperation.agentTitle), AgentType.codex);
  });
  test('exposes every operation label and agent mapping', () {
    expect(
      AiAssistOperation.values.map((operation) => operation.label),
      <String>[
        'Commit Messages',
        'Merge Conflicts',
        'Pull Request Details',
        'Branch Names',
        'Reading Diffs',
        'Workspace Identity',
        'Agent Titles',
        'Agent Work Reports',
        'Speech Messages',
        'Editor Assistant',
      ],
    );
    for (final type in AgentType.values) {
      expect(aiAssistAgentTypeForId(aiAssistAgentIdForType(type)), type);
    }
    expect(aiAssistAgentTypeForId(aiAssistCustomAgentId), isNull);
    expect(isCustomAiAssistAgentId(aiAssistCustomAgentId), isTrue);
    expect(
      selectableAiAssistAgentTypes.map(
        (type) => agentDescriptorFor(type).displayName,
      ),
      containsAll(<String>[
        'Codex',
        'Claude Code',
        'GitHub Copilot',
        'Cursor',
        'Antigravity',
        'OpenCode',
        'OpenCode 2',
        'Pi',
        'Amp',
        'Grok Build',
        'Devin',
        'fx',
      ]),
    );
  });

  test('AI Assist registry is the complete selectable-agent source', () {
    expect(selectableAiAssistAgentTypes, aiAssistCapabilities.keys.toList());
    for (final spec in aiAssistCapabilities.values) {
      expect(aiAssistAgentTypeForId(spec.id), spec.agentType);
    }
  });

  test(
    'AI Assist capabilities reuse the canonical agent descriptor identity',
    () {
      for (final entry in aiAssistCapabilities.entries) {
        final descriptor = agentDescriptorFor(entry.key);
        final capability = entry.value;

        expect(capability.agentType, entry.key);
        expect(capability.id, descriptor.id);
        expect(capability.label, descriptor.displayName);
        expect(capability.binary, descriptor.defaultCommand);
      }
    },
  );

  test('AI Assist capability lookup uses AgentType directly', () {
    expect(
      aiAssistCapabilityFor(AgentType.codex),
      same(aiAssistCapabilities[AgentType.codex]),
    );
    expect(aiAssistCapabilityFor(null), isNull);
  });

  test('Codex Copilot and Cursor preserve secure launch contracts', () {
    expect(selectableAiAssistAgentTypes.take(4), <AgentType>[
      .claude,
      .codex,
      .copilot,
      .cursor,
    ]);
    final codex = aiAssistCapabilityFor(.codex)!;
    expect(codex.defaultModelId, 'gpt-5.5');
    expect(
      codex.diffOnlyAccess,
      AiAssistDiffOnlyAccess.codexRestrictedFilesystem,
    );
    expect(codex.readOnlyGuarantee, isTrue);
    expect(
      codex.buildArgs(
        prompt: 'check',
        model: 'gpt-5.5',
        thinkingLevel: 'high',
        timeoutSeconds: 60,
      ),
      containsAllInOrder(<String>[
        'exec',
        '--ephemeral',
        '--skip-git-repo-check',
        '-s',
        'read-only',
        '--model',
        'gpt-5.5',
        '-c',
        'model_reasoning_effort=high',
      ]),
    );
    final copilot = aiAssistCapabilityFor(.copilot)!;
    expect(copilot.diffOnlyAccess, AiAssistDiffOnlyAccess.toolFree);
    expect(copilot.diffOnlyArgs, contains('--excluded-tools=*'));
    expect(copilot.maxPromptBytes, 24000);
    final cursor = aiAssistCapabilityFor(.cursor)!;
    expect(cursor.maxPromptBytes, 24000);
    expect(
      cursor.buildArgs(prompt: 'compare', model: 'auto', timeoutSeconds: 30),
      containsAllInOrder(<String>[
        '--print',
        '--mode',
        'ask',
        '--trust',
        '--output-format',
        'text',
        '--model',
        'auto',
        'compare',
      ]),
    );
  });

  test('AI Assist settings expose canonical AgentType identity', () {
    const settings = AiAssistSettings();
    const prompt = AiAssistPromptSettings(agent: 'devin');

    expect(settings.agentType, AgentType.codex);
    expect(prompt.agentType, AgentType.devin);
  });

  test('AI Assist model helpers accept canonical AgentType', () {
    const settings = AiAssistSettings(
      selectedModelByAgent: <String, String>{'devin': 'gpt-5-5-high'},
      discoveredModelsByAgent: <String, List<AiAssistDiscoveredModel>>{
        'devin': <AiAssistDiscoveredModel>[
          AiAssistDiscoveredModel(id: 'gpt-5-5-high', label: 'GPT-5.5 High'),
        ],
      },
      discoveredDefaultModelByAgent: <String, String>{'devin': 'gpt-5-5-high'},
    );

    expect(settings.modelForType(AgentType.devin), 'gpt-5-5-high');
    expect(settings.discoveredModelsForType(AgentType.devin), hasLength(1));
    expect(
      settings.discoveredDefaultModelForType(AgentType.devin),
      'gpt-5-5-high',
    );
    expect(modelIdForAgentType(settings, AgentType.devin), 'gpt-5-5-high');
    expect(modelsForAgentType(AgentType.devin, settings), isNotEmpty);
    expect(
      defaultModelIdForAgentType(AgentType.devin, settings),
      isA<String>(),
    );
  });

  test('keeps legacy agent-keyed settings JSON wire compatible', () {
    final settings = AiAssistSettings.fromJson(<String, Object?>{
      'agent': 'devin',
      'selectedModelByAgent': <String, String>{'devin': 'gpt-5-5-high'},
      'discoveredModelsByAgent': <String, Object?>{
        'devin': <Object?>[
          <String, Object?>{'id': 'gpt-5-5-high', 'label': 'GPT-5.5 High'},
        ],
      },
      'discoveredDefaultModelByAgent': <String, String>{
        'devin': 'gpt-5-5-high',
      },
    });

    expect(settings.modelForType(AgentType.devin), 'gpt-5-5-high');
    expect(settings.discoveredModelsForType(AgentType.devin), hasLength(1));
    expect(settings.toMap()['selectedModelByAgent'], <String, String>{
      'devin': 'gpt-5-5-high',
    });
  });

  test('rejects unknown persisted AI Assist agent ids', () {
    final unknownAgent = throwsA(
      predicate<Object>(
        (error) => error.toString().contains('Unknown AI Assist agent id'),
      ),
    );

    expect(
      () => AiAssistSettings.fromJson(<String, Object?>{'agent': 'unknown'}),
      unknownAgent,
    );
    expect(
      () => AiAssistSettings.fromJson(<String, Object?>{
        'agent': 'codex',
        'promptSettingsByOperation': <String, Object?>{
          'commitMessage': <String, Object?>{'agent': 'unknown'},
        },
      }),
      unknownAgent,
    );
  });

  test('parses Devin model-list output', () {
    final models = parseDevinModels('''
GPT-5.5 (gpt-5.5)
  gpt-5-5-low      GPT-5.5 Low Thinking  [272K context]
  gpt-5-5-high     GPT-5.5 High Thinking  [272K context]

Claude Sonnet 4.6 (claude-sonnet-4.6)
  claude-sonnet-4-6  Claude Sonnet 4.6  [200K context]
''');

    expect(models.map((model) => (model.id, model.label)), <(String, String)>[
      ('gpt-5-5-low', 'GPT-5.5 Low Thinking'),
      ('gpt-5-5-high', 'GPT-5.5 High Thinking'),
      ('claude-sonnet-4-6', 'Claude Sonnet 4.6'),
    ]);
  });

  test('registers Devin non-interactive AI Assist command contract', () {
    final spec = aiAssistCapabilities[AgentType.devin]!;

    expect(spec.binary, 'devin');
    expect(spec.modelsCommand, <String>['models', 'list']);
    expect(spec.modelCanInherit, isTrue);
    expect(
      spec.buildArgs(
        prompt: 'Summarize the change',
        model: 'gpt-5-5-high',
        thinkingLevel: null,
        timeoutSeconds: 120,
      ),
      <String>[
        '--print',
        '--permission-mode',
        'auto',
        '--respect-workspace-trust',
        'false',
        '--model',
        'gpt-5-5-high',
        'Summarize the change',
      ],
    );
  });

  test('round-trips settings through the generated mapper', () {
    const settings = AiAssistSettings(
      agent: 'custom',
      customCommand: 'generate',
      selectedModelByAgent: <String, String>{'codex': 'gpt-5'},
      selectedThinkingByOperation: <AiAssistOperation, Map<String, String>>{
        AiAssistOperation.commitMessage: <String, String>{'gpt-5': 'high'},
      },
      promptSettingsByOperation: <AiAssistOperation, AiAssistPromptSettings>{
        AiAssistOperation.commitMessage: AiAssistPromptSettings(
          agent: 'claude',
          model: 'opus',
        ),
      },
    );

    expect(AiAssistSettings.fromJson(settings.toMap()), settings);
  });

  test('resolves prompt agent and model overrides independently', () {
    const settings = AiAssistSettings(
      agent: 'codex',
      selectedModelByAgent: <String, String>{
        'codex': 'gpt-global',
        'claude': 'sonnet',
        'opencode': 'provider/reading-model',
      },
      promptSettingsByOperation: <AiAssistOperation, AiAssistPromptSettings>{
        AiAssistOperation.commitMessage: AiAssistPromptSettings(
          agent: 'claude',
        ),
        AiAssistOperation.pullRequestDetails: AiAssistPromptSettings(
          model: 'gpt-pull-request',
        ),
        AiAssistOperation.readingDiff: AiAssistPromptSettings(
          agent: 'opencode',
        ),
      },
    );

    expect(settings.promptSettingsFor(.commitMessage).agent, 'claude');
    expect(settings.agentTypeFor(.commitMessage), AgentType.claude);
    expect(settings.modelForOperation(.commitMessage), 'sonnet');
    expect(settings.promptSettingsFor(.pullRequestDetails).agent, isNull);
    expect(settings.agentTypeFor(.pullRequestDetails), AgentType.codex);
    expect(settings.modelForOperation(.pullRequestDetails), 'gpt-pull-request');
    expect(settings.promptSettingsFor(.readingDiff).agent, 'opencode');
    expect(settings.agentTypeFor(.readingDiff), AgentType.opencode);
    expect(settings.modelForOperation(.readingDiff), 'provider/reading-model');
    expect(settings.modelForOperation(.workspaceIdentity), 'gpt-global');
  });

  test('keeps operation reasoning overrides isolated with global fallback', () {
    const settings = AiAssistSettings(
      selectedThinkingByModel: <String, String>{'gpt-5.5': 'low'},
      selectedThinkingByOperation: <AiAssistOperation, Map<String, String>>{
        AiAssistOperation.commitMessage: <String, String>{'gpt-5.5': 'high'},
      },
    );

    expect(settings.thinkingForOperation(.commitMessage, 'gpt-5.5'), 'high');
    expect(
      settings.thinkingForOperation(.pullRequestDetails, 'gpt-5.5'),
      'low',
    );
  });

  test('reports whether prompt settings inherit each global value', () {
    const inherited = AiAssistPromptSettings(model: '  ');
    const overridden = AiAssistPromptSettings(agent: 'claude', model: 'sonnet');

    expect(inherited.inheritsAgent, isTrue);
    expect(inherited.inheritsModel, isTrue);
    expect(overridden.inheritsAgent, isFalse);
    expect(overridden.inheritsModel, isFalse);
  });

  test('tells a custom agent from a built-in one', () {
    final custom = AiAssistSettings.defaults.copyWith(agent: 'custom');
    final builtIn = AiAssistSettings.defaults.copyWith(agent: 'claude');
    expect(custom.usesCustomAgent, isTrue);
    expect(builtIn.usesCustomAgent, isFalse);
    expect(AiAssistPromptSettings(agent: 'custom').usesCustomAgent, isTrue);
    expect(AiAssistPromptSettings(agent: 'claude').usesCustomAgent, isFalse);
  });

  test('keeps a discovered thinking level through JSON', () {
    final level = AiAssistDiscoveredThinkingLevel(id: 'high', label: 'High');
    expect(
      AiAssistDiscoveredThinkingLevelMapper.fromMap(level.toMap()),
      level,
    );
  });
}
