import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/agents_page.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

void main() {
  for (final (width, oneRow) in const [(360.0, false), (580.0, true)]) {
    testWidgets('the tools of a phone at $width', (tester) async {
      tester.view
        ..physicalSize = Size(width, 780)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final container = ProviderContainer(
        overrides: <Override>[
          webLanguageProvider.overrideWithBuild((_, _) => .english),
          hostCatalogProvider.overrideWith(
            (_, _) async => HostCatalog(
              projects: [project('alera')],
              workspaces: [workspace('fix')],
              agents: [
                AgentPresenceSummary(
                  terminalSessionId: 's-work',
                  workspaceId: 'fix',
                  tabId: 'work',
                  agentType: 'claude',
                  state: 'working',
                  stateStartedAtRevision: '2026-12-30T01:02:03.000000Z',
                  prompt: 'Running tests',
                ),
              ],
            ),
          ),
          agentActivityProvider.overrideWithBuild((_, _) async => {}),
        ],
      );
      addTearDown(container.dispose);
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            home: Scaffold(
              body: AgentsPage(runtimeId: fixtureHost, onOpen: (_, {tabId}) {}),
            ),
          ),
        ),
      );
      for (var frame = 0; frame < 6; frame++) {
        await tester.pump(const Duration(milliseconds: 50));
      }

      final search = tester.getCenter(find.byType(TextField)).dy;
      final unread = tester.getCenter(find.byType(FilterChip)).dy;
      final types = tester.getCenter(find.text('All Agents')).dy;
      expect((search - unread).abs() < 4, oneRow);
      expect((types - unread).abs(), lessThan(4));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }
}
