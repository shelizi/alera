import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/create_workspace_screen.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

Future<void> _pump(
  WidgetTester tester,
  FakeTerminalClient client, {
  List<WorkspaceSummary> workspaces = const [],
  ValueNotifier<Locale>? locale,
}) async {
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
        terminalClientProvider('host-1').overrideWith((ref) async => client),
      ],
      child: ValueListenableBuilder<Locale>(
        valueListenable: locale ?? const AlwaysStoppedAnimation(Locale('en')),
        builder: (_, language, _) => MaterialApp(
          locale: language,
          supportedLocales: mobileSupportedLocales,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: CreateWorkspaceScreen(
            hostId: 'host-1',
            projects: const [
              ProjectSummary(
                id: 'project-1',
                name: 'Alera',
                repoPath: '/repo/alera',
              ),
            ],
            workspaces: workspaces,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

AleraDropdownField<String> _field(WidgetTester tester, String label) =>
    tester.widget<AleraDropdownField<String>>(
      find.byWidgetPredicate(
        (widget) =>
            widget is AleraDropdownField<String> && widget.labelText == label,
      ),
    );

class _RejectedWorkspaceClient extends FakeTerminalClient {
  @override
  Future<WorkspaceCreationResult> createManagedWorkspace({
    required String projectId,
    required String branch,
    String? sourceBranch,
    bool reuseExistingBranch = false,
    String? name,
    String? parentWorkspaceId,
  }) async {
    calls.add('createWorkspace $projectId $branch $sourceBranch');
    throw StateError('Rejected branch {name}: $branch');
  }
}

void main() {
  testWidgets(
    'workspace rejection switches locales without resending a request',
    (tester) async {
      final locale = ValueNotifier(const Locale('en'));
      addTearDown(locale.dispose);
      final client = _RejectedWorkspaceClient()..projectBranches = ['main'];
      addTearDown(client.dispose);
      await _pump(tester, client, locale: locale);
      const branch = 'feature/rejected';
      await tester.enterText(
        find.widgetWithText(TextField, 'Branch Name'),
        branch,
      );
      await tester.pump();
      await tester.tap(find.text('Create Workspace'));
      await tester.pumpAndSettle();
      for (final language in mobileSupportedLocales) {
        locale.value = language;
        await tester.pumpAndSettle();
        expect(
          find.text(
            translateMobile(language, 'Could not create workspace: {error}', {
              'error': 'Bad state: Rejected branch {name}: $branch',
            }),
          ),
          findsOneWidget,
        );
        expect(find.text(branch), findsOneWidget);
        expect(
          client.calls.where((call) => call.startsWith('createWorkspace')),
          ['createWorkspace project-1 $branch main'],
        );
      }
      expect(find.byType(WorkspaceTabsScreen), findsNothing);
    },
  );

  testWidgets('manual form opens directly without an agent or extra step', (
    tester,
  ) async {
    final client = FakeTerminalClient()..projectBranches = ['develop', 'main'];
    addTearDown(client.dispose);
    await _pump(tester, client);
    expect(_field(tester, 'Project').value, 'project-1');
    expect(_field(tester, 'Source Branch').value, 'main');
    expect(find.text('Agent Profile'), findsNothing);
    expect(find.text('From Prompt'), findsNothing);
    expect(find.text('Manual'), findsNothing);
    expect(find.text('Create Another'), findsNothing);
    expect(find.text('Advanced'), findsOneWidget);
    expect(find.text('Display Name (Optional)'), findsNothing);
    expect(
      find.widgetWithText(FilledButton, 'Create Workspace'),
      findsOneWidget,
    );
    expect(
      tester
          .widget<FilledButton>(
            find.widgetWithText(FilledButton, 'Create Workspace'),
          )
          .onPressed,
      isNull,
    );

    await tester.enterText(
      find.widgetWithText(TextField, 'Branch Name'),
      'feature/one',
    );
    await tester.pump();
    await tester.tap(find.text('Create Workspace'));
    await tester.pumpAndSettle();
    expect(find.byType(WorkspaceTabsScreen), findsOneWidget);
    expect(
      client.calls.where((call) => call.startsWith('launchAgentProfile')),
      isEmpty,
    );
    expect(find.text('New Workspace'), findsNothing);
  });

  testWidgets(
    'existing branch mode uses available branches without a duplicate name field',
    (tester) async {
      final client = FakeTerminalClient()
        ..projectBranches = ['main', 'origin/main', 'feature/reuse'];
      addTearDown(client.dispose);
      await _pump(
        tester,
        client,
        workspaces: const [
          WorkspaceSummary(
            id: 'main-1',
            projectId: 'project-1',
            name: 'Main',
            path: '/repo/alera',
            branch: 'main',
            kind: 'main',
          ),
        ],
      );
      await tester.tap(find.text('Reuse Existing Branch'));
      await tester.pumpAndSettle();
      final branches = _field(tester, 'Existing Branch');
      expect(branches.entries.map((entry) => entry.value), ['feature/reuse']);
      expect(branches.value, 'feature/reuse');
      expect(find.widgetWithText(TextField, 'Branch Name'), findsNothing);
      await tester.tap(find.text('Create Workspace'));
      await tester.pumpAndSettle();
      expect(find.byType(WorkspaceTabsScreen), findsOneWidget);
      expect(
        client.calls.where((call) => call.startsWith('launchAgentProfile')),
        isEmpty,
      );
    },
  );
}
