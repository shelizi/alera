import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/ai_assist/presentation/ai_assist_agent_choice.dart';
import 'package:alera/src/features/settings/presentation/panes/ai_assist_setting_rows.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  // "Cursor" is also the caret of the terminal, which is translated.
  testWidgets('an agent keeps its product name', (tester) async {
    for (final locale in supportedAleraLocales) {
      await tester.pumpWidget(
        MaterialApp(
          locale: locale,
          supportedLocales: supportedAleraLocales,
          localizationsDelegates: const <LocalizationsDelegate<dynamic>>[
            AleraLocalizationsDelegate(),
            ...GlobalMaterialLocalizations.delegates,
          ],
          home: Scaffold(
            body: AiAssistAgentRow(
              value: const AiAssistAgentChoice.agent(AgentType.cursor),
              onChanged: (_) {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Cursor'), findsOneWidget, reason: '$locale');
    }
  });
}
