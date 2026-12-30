import 'package:alera_management_ui/alera_management_ui.dart';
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

class _MemoryFilterStore implements AgentTypeFilterStore {
  _MemoryFilterStore([Set<String> initial = const {}])
    : saved = Set<String>.from(initial);
  Set<String> saved;
  @override
  Future<Set<String>> load() async => Set<String>.from(saved);
  @override
  Future<void> save(Set<String> keys) async {
    saved = Set<String>.from(keys);
  }
}

void main() {
  testWidgets(
    'orders waiting, working, then finished and filters by Agent type',
    (tester) async {
      final store = _MemoryFilterStore();
      final filter = AgentTypeFilterController(store: store);
      addTearDown(filter.dispose);
      final rev = '2026-12-30T01:02:03.000000Z';
      final doneAt = DateTime.parse(rev).microsecondsSinceEpoch;
      final container = ProviderContainer(
        overrides: <Override>[
          webLanguageProvider.overrideWithBuild((_, _) => .english),
          hostCatalogProvider.overrideWith(
            (_, _) async => HostCatalog(
              projects: [project('alera')],
              workspaces: [workspace('fix')],
              agents: [
                AgentPresenceSummary(
                  terminalSessionId: 's-wait',
                  workspaceId: 'fix',
                  tabId: 'wait',
                  agentType: 'claude',
                  state: 'waiting',
                  stateStartedAtRevision: rev,
                  prompt: 'Need approval',
                ),
                AgentPresenceSummary(
                  terminalSessionId: 's-work',
                  workspaceId: 'fix',
                  tabId: 'work',
                  agentType: 'antigravity',
                  state: 'working',
                  stateStartedAtRevision: rev,
                  prompt: 'Running tests',
                ),
                AgentPresenceSummary(
                  terminalSessionId: 's-unknown',
                  workspaceId: 'fix',
                  tabId: 'unk',
                  agentType: '',
                  state: 'done',
                  stateStartedAtRevision: rev,
                  prompt: 'Finished unknown',
                ),
              ],
            ),
          ),
          agentActivityProvider.overrideWithBuild(
            (_, _) async => {
              'unk': MobileAgentActivity(
                tabId: 'unk',
                sessionId: 's-unknown',
                agentType: '',
                finishedAt: doneAt,
                workspaceId: 'fix',
                title: 'Mystery Tab',
                preview: 'Done output',
              ),
            },
          ),
        ],
      );
      addTearDown(container.dispose);

      Future<void> pumpFrames() async {
        for (var i = 0; i < 6; i++) {
          await tester.pump(const Duration(milliseconds: 50));
        }
      }

      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            home: Scaffold(
              body: AgentsPage(
                runtimeId: fixtureHost,
                onOpen: (_, {tabId}) {},
                typeFilter: filter,
              ),
            ),
          ),
        ),
      );
      await pumpFrames();

      double top(String text) => tester.getTopLeft(find.text(text)).dy;
      expect(top('Needs You (1)'), lessThan(top('Working (1)')));
      expect(top('Working (1)'), lessThan(top('Finished (1)')));

      expect(find.text('Claude Code (1)'), findsOneWidget);
      expect(find.text('Antigravity (1)'), findsOneWidget);
      expect(find.text('Unknown (1)'), findsOneWidget);

      await tester.tap(
        find.byKey(const ValueKey('web-agent-feed-type-filter-agy')),
      );
      await pumpFrames();
      expect(find.text('Running tests'), findsOneWidget);
      expect(find.text('Need approval'), findsNothing);
      expect(find.text('Finished unknown'), findsNothing);
      expect(store.saved, {'agy'});

      await tester.tap(
        find.byKey(const ValueKey('web-agent-feed-type-filter-unknown')),
      );
      await pumpFrames();
      expect(find.text('Finished unknown'), findsOneWidget);
      expect(store.saved, {'agy', 'unknown'});

      await tester.tap(
        find.byKey(const ValueKey('web-agent-feed-type-filter-clear')),
      );
      await pumpFrames();
      expect(find.text('Need approval'), findsOneWidget);
      expect(store.saved, isEmpty);
    },
  );
}
