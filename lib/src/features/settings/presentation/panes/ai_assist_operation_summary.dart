import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_diff_only_execution.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_registry.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';

/// The line of a closed operation row: which agent and model run it, or what
/// the user has to fix.
({String text, bool needsAttention}) aiAssistOperationSummary(
  AleraLocalizations words,
  AiAssistSettings settings,
  AiAssistOperation operation, {
  String? discoveryError,
  bool testFailed = false,
}) {
  final restricted =
      operation == AiAssistOperation.readingDiff ||
      operation == AiAssistOperation.mergeConflicts;
  final agentType = restricted
      ? restrictedAgentTypeForOperation(settings, operation)
      : settings.agentTypeFor(operation);
  if (agentType == null) {
    final missing = settings.customCommand.trim().isEmpty;
    return (
      text: words.translate(
        missing ? 'Custom command not set' : 'Custom Command',
      ),
      needsAttention: missing,
    );
  }
  final model = modelForAgentType(
    agentType,
    (restricted
            ? restrictedModelForSettingsType(settings, operation, agentType)
            : settings.modelForOperation(operation)) ??
        defaultModelIdForAgentType(agentType, settings),
    extraModels: discoveredModelsForAgentType(settings, agentType),
  );
  final problem = testFailed
      ? words.translate('Test failed')
      : discoveryError == null
      ? null
      : words.translate('The model list could not be read');
  return (
    text: <String>[
      agentDisplayName(agentType),
      words.translate(model.label),
      ?problem,
    ].join(' · '),
    needsAttention: problem != null,
  );
}
