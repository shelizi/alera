import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/presentation/sleep_workspace_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const workspace = WorkspaceSummary(
    id: 'workspace-1',
    projectId: 'project-1',
    name: 'Alera',
    path: '/repo/alera',
    branch: 'main',
  );

  testWidgets(
    'sleep confirmation changes language while retaining the workspace',
    (tester) async {
      final language = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(language.dispose);
      bool? result;
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: language,
          builder: (_, value, _) => MaterialApp(
            locale: value,
            supportedLocales: const [Locale('en'), Locale('ja')],
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: Builder(
              builder: (context) => TextButton(
                onPressed: () async {
                  result = await showSleepWorkspaceDialog(
                    context,
                    workspace: workspace,
                  );
                },
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Open'));
      await tester.pumpAndSettle();
      expect(find.text('Sleep Workspace?'), findsOneWidget);
      language.value = const Locale('ja');
      await tester.pumpAndSettle();
      expect(find.text('ワークスペースをスリープしますか？'), findsOneWidget);
      expect(find.textContaining('Alera'), findsOneWidget);
      expect(result, isNull);
      await tester.tap(find.widgetWithText(FilledButton, 'スリープ'));
      await tester.pumpAndSettle();
      expect(result, isTrue);
    },
  );
  testWidgets('Sleep Workspace Always Requires Confirmation', (tester) async {
    bool? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              result = await showSleepWorkspaceDialog(
                context,
                workspace: workspace,
              );
            },
            child: const Text('Open'),
          ),
        ),
      ),
    );

    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();

    expect(find.text('Sleep Workspace?'), findsOneWidget);
    expect(
      find.textContaining('all tabs and terminal sessions'),
      findsOneWidget,
    );

    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(result, isFalse);
  });

  testWidgets('Sleep Workspace Returns Confirmation', (tester) async {
    bool? result;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              result = await showSleepWorkspaceDialog(
                context,
                workspace: workspace,
              );
            },
            child: const Text('Open'),
          ),
        ),
      ),
    );

    await tester.tap(find.text('Open'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sleep'));
    await tester.pumpAndSettle();

    expect(result, isTrue);
  });
}
