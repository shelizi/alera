import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_terminal_client.dart';

void main() {
  for (final kind in ['terminal']) {
    for (final mode in [
      'unsupported',
      'generate',
      'regenerate',
      'assigned',
      'busy',
      'error',
    ]) {
      testWidgets('$kind title action handles $mode', (tester) async {
        final client = _TitleClient()
          ..supportsAgentTitles = mode != 'unsupported'
          ..failGeneration = mode == 'error'
          ..tabs = [
            WorkspaceTabSummary(
              id: 'tab',
              workspaceId: 'workspace-1',
              kind: kind,
              title: 'Agent Task',
              payload: {
                'terminalSessionId': 'session-tab',
                if (mode == 'regenerate') 'agentTitleSource': 'generated',
                if (mode == 'assigned') ...{
                  'agentTitleSource': 'assigned',
                  'manualTitle': true,
                },
                if (mode == 'busy') 'agentTitleStatus': 'generating',
              },
            ),
          ];
        addTearDown(client.dispose);
        await tester.pumpWidget(
          ProviderScope(
            overrides: [
              terminalClientProvider('host')
                  .overrideWith((ref) async => client),
              workspaceClientProvider('host')
                  .overrideWith((ref) async => client),
            ],
            child: const MaterialApp(
              home: WorkspaceTabsScreen(
                hostId: 'host',
                workspace: WorkspaceSummary(
                  id: 'workspace-1',
                  projectId: 'project',
                  name: 'Workspace',
                  path: '/repo',
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        await tester.longPress(find.text('Agent Task'));
        await tester.pumpAndSettle();
        final label = mode == 'busy'
            ? 'Generating title...'
            : mode == 'regenerate' || mode == 'assigned'
            ? 'Regenerate Title'
            : 'Generate Title';
        expect(
          find.text(label),
          mode == 'unsupported' ? findsNothing : findsOneWidget,
        );
        expect(find.text('Use Automatic Title'), findsNothing);
        if (kind == 'terminal' && mode != 'unsupported') {
          expect(
            tester.getTopLeft(find.text('Rename Tab')).dy,
            lessThan(tester.getTopLeft(find.text(label)).dy),
          );
        }
        if (mode == 'busy') {
          expect(find.byTooltip('Generating title...'), findsOneWidget);
          expect(
            tester
                .widget<ListTile>(
                  find.ancestor(
                    of: find.text(label),
                    matching: find.byType(ListTile),
                  ),
                )
                .enabled,
            isFalse,
          );
        } else if (mode != 'unsupported') {
          await tester.tap(find.text(label));
          await tester.pumpAndSettle();
          expect(client.calls, contains('generateTitle:tab'));
          expect(find.text('Agent Task'), findsOneWidget);
          if (mode == 'error') {
            expect(
              find.textContaining('Could not generate title:'),
              findsOneWidget,
            );
          }
        }
      });
    }
  }

  testWidgets('a name of the user can be given up', (tester) async {
    final client = _TitleClient()
      ..supportsAgentTitles = false
      ..tabs = [
        const WorkspaceTabSummary(
          id: 'tab',
          workspaceId: 'workspace-1',
          kind: 'terminal',
          title: 'Mine',
          payload: {
            'terminalSessionId': 'session-tab',
            'manualTitle': true,
            'agentTitleSource': 'manual',
          },
        ),
      ];
    addTearDown(client.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host').overrideWith((ref) async => client),
          workspaceClientProvider('host').overrideWith((ref) async => client),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.longPress(find.text('Mine'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Use Automatic Title'));
    await tester.pumpAndSettle();
    expect(client.calls, contains('useAutomaticTitle:tab'));
  });
}

class _TitleClient extends FakeTerminalClient
    implements MobileAgentTitleClient, MobileAutomaticTabTitleClient {
  @override
  bool get supportsAutomaticTabTitle => true;
  @override
  Future<void> useAutomaticTabTitle(WorkspaceTabSummary tab) async =>
      calls.add('useAutomaticTitle:${tab.id}');
  @override
  bool supportsAgentTitles = true;
  bool failGeneration = false;
  @override
  Future<void> generateAgentTitle(WorkspaceTabSummary tab) async {
    calls.add('generateTitle:${tab.id}');
    if (failGeneration) throw StateError('Provider unavailable');
  }
}
