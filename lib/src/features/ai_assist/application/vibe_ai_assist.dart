part of 'ai_assist_registry.dart';

// Mirrors `guard_vibe_prompt` in alera-core: Vibe inlines the file behind any
// `@path` in a prompt, and a word joiner after the `@` stops that.
const String _guardedMention = '@\u2060';

String _guardVibePrompt(String prompt) =>
    prompt.replaceAll('@', _guardedMention);

String _restoreVibeOutput(String output) =>
    output.replaceAll(_guardedMention, '@');

final AiAssistCapability vibeAiAssistAgentSpec = AiAssistCapabilitySpec(
  agentType: .vibe,
  promptDelivery: .stdin,
  // Vibe has no command that lists the models configured in its config.toml.
  modelsCommand: null,
  parseModels: parseLineModels,
  models: const <AiAssistModel>[],
  defaultModelId: null,
  modelCanInherit: true,
  // The arguments below already refuse every tool.
  diffOnlyAccess: .toolFree,
  guardPrompt: _guardVibePrompt,
  restoreOutput: _restoreVibeOutput,
  // Mirrors `vibe_headless_arguments` in alera-core.
  buildArgs:
      ({
        required model,
        thinkingLevel,
        required prompt,
        required timeoutSeconds,
      }) => <String>[
        '--prompt',
        '--output',
        'text',
        '--approval-policy',
        'ask',
        '--disabled-tools',
        're:.*',
        if (model.trim().isNotEmpty) ...<String>['--model', model],
        if (thinkingLevel != null) ...<String>['--thinking', thinkingLevel],
      ],
);
