import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/settings/presentation/panes/ai_assist_operation_summary.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const words = AleraLocalizations(Locale('en'));

  test('names the agent that runs a prompt', () {
    final summary = aiAssistOperationSummary(
      words,
      AiAssistSettings.defaults,
      AiAssistOperation.commitMessage,
    );
    expect(summary.text, startsWith('Codex · '));
    expect(summary.needsAttention, isFalse);
  });

  test('a failed model list stays visible on the closed row', () {
    final summary = aiAssistOperationSummary(
      words,
      AiAssistSettings.defaults,
      AiAssistOperation.commitMessage,
      discoveryError: 'timeout',
    );
    expect(summary.text, contains('The model list could not be read'));
    expect(summary.needsAttention, isTrue);
  });
}
