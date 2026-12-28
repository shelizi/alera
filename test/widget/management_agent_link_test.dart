import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_open_agents.dart';
import 'package:alera/src/features/management_agent/presentation/management_agent_link.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

/// Answers for the open Agents of the tabs named.
class RoomAgentsHost {
  RoomAgentsHost(List<String> tabs, {bool resumed = false})
    : _agents = {
        for (final tab in tabs)
          tab: {
            'tabId': tab,
            'workspaceId': 'workspace',
            'title': 'Tab $tab',
            'agentName': 'Codex',
            'state': 'done',
            'link': 'none',
            'resumed': resumed,
          },
      };
  final Map<String, Map<String, Object?>> _agents;
  final asked = <Object?>[];
  bool refuse = false;

  late final agents = ManagementRoomAgents(
    ManagementAgentClient((type, payload, _) async {
      final change = !type.endsWith('.roomAgents');
      if (change) {
        asked.add(payload);
        if (refuse) throw StateError('gone');
      }
      if (type.endsWith('.followRoomAgent')) {
        _agents[payload['tabId']]!.addAll({
          'link': 'followed',
          'assignmentId': 'added-${payload['tabId']}',
        });
      } else if (change) {
        _agents.values
            .firstWhere(
              (agent) => agent['assignmentId'] == payload['assignmentId'],
            )
            .addAll({'link': 'none', 'assignmentId': null});
      }
      return {'agents': _agents.values.toList()};
    }),
    null,
  );
}

const _notice = Key('management-agent-link-notice');

void main() {
  Future<ProviderContainer> pump(WidgetTester tester, String tab) async {
    final container = ProviderContainer();
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          home: Scaffold(
            body: ManagementAgentLinkNotice(
              tabId: tab,
              child: const _Terminal(),
            ),
          ),
        ),
      ),
    );
    return container;
  }

  testWidgets('a resumed Agent without its work is added from its tab', (
    tester,
  ) async {
    final container = await pump(tester, 'lost');
    final terminal = tester.state(find.byType(_Terminal));
    expect(find.byKey(_notice), findsNothing);
    final host = RoomAgentsHost(['lost'], resumed: true);
    addTearDown(host.agents.dispose);
    container.read(managementOpenAgentsProvider.notifier).follow(host.agents);
    await tester.pumpAndSettle();
    expect(find.text('Does Not Report to the Chat'), findsOneWidget);

    host.refuse = true;
    await tester.tap(find.text('Add to Chat'));
    await tester.pumpAndSettle();
    expect(find.byKey(_notice), findsOneWidget);
    host.refuse = false;
    await tester.tap(find.text('Add to Chat'));
    await tester.pumpAndSettle();
    expect(host.asked, hasLength(2));
    expect(find.byKey(_notice), findsNothing);
    // The Terminal was not started anew.
    expect(tester.state(find.byType(_Terminal)), same(terminal));
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
  });

  testWidgets('the notice can be closed, and a new Agent has none', (
    tester,
  ) async {
    final container = await pump(tester, 'closed');
    final host = RoomAgentsHost(['closed'], resumed: true);
    addTearDown(host.agents.dispose);
    container.read(managementOpenAgentsProvider.notifier).follow(host.agents);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Close'));
    await tester.pumpAndSettle();
    expect(find.byKey(_notice), findsNothing);
    expect(host.asked, isEmpty);

    final other = await pump(tester, 'new');
    final fresh = RoomAgentsHost(['new']);
    addTearDown(fresh.agents.dispose);
    other.read(managementOpenAgentsProvider.notifier).follow(fresh.agents);
    await tester.pumpAndSettle();
    expect(find.byKey(_notice), findsNothing);
  });
}

class _Terminal extends StatefulWidget {
  const _Terminal();
  @override
  State<_Terminal> createState() => _TerminalState();
}

class _TerminalState extends State<_Terminal> {
  @override
  Widget build(BuildContext context) => const SizedBox.expand();
}
