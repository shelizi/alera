import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_open_agents.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_link.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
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
    ManagementAgentClient.mobile((type, payload, _) async {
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

class _Client implements MobileRuntimeClient {
  _Client(this.mode, {this.capabilities = const {'mobileManagementRoomsV1'}});
  final String mode;
  final Set<String> capabilities;

  @override
  Set<String> get runtimeCapabilities => capabilities;
  @override
  Stream<MobileRuntimeEvent> get events => const Stream.empty();
  @override
  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async => {
    'mode': mode,
    'enabled': mode != 'disabled',
    'canControl': mode == 'control' || mode == 'review',
    'canReview': mode == 'review',
  };
  @override
  Object? noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

const _notice = Key('mobile-agent-link-notice');

void main() {
  Future<void> pump(
    WidgetTester tester,
    RoomAgentsHost? host,
    Widget child,
  ) async {
    addTearDown(() => host?.agents.dispose());
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          mobileOpenAgentsProvider('host')
              .overrideWith((ref) async => host?.agents),
        ],
        child: MaterialApp(home: Scaffold(body: child)),
      ),
    );
    await tester.pumpAndSettle();
  }

  for (final (mode, offers) in [
    ('disabled', false),
    ('readOnly', false),
    ('control', true),
    ('review', true),
  ]) {
    test('a phone with $mode access offers it: $offers', () async {
      final container = ProviderContainer(
        overrides: [
          workspaceClientProvider('host')
              .overrideWith((ref) async => _Client(mode)),
        ],
      );
      addTearDown(container.dispose);
      container.listen(mobileOpenAgentsProvider('host'), (_, _) {});
      final agents = await container.read(
        mobileOpenAgentsProvider('host').future,
      );
      expect(agents != null, offers);
    });
  }

  test('an older Host is asked for nothing', () async {
    final container = ProviderContainer(
      overrides: [
        workspaceClientProvider('host')
            .overrideWith((ref) async => _Client('review', capabilities: {})),
      ],
    );
    addTearDown(container.dispose);
    container.listen(mobileOpenAgentsProvider('host'), (_, _) {});
    expect(
      await container.read(mobileOpenAgentsProvider('host').future),
      isNull,
    );
  });

  testWidgets('a resumed Agent without its work is added from its tab', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(360, 640));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final host = RoomAgentsHost(['lost'], resumed: true);
    await pump(
      tester,
      host,
      const MobileAgentLinkNotice(
        hostId: 'host',
        tabId: 'lost',
        active: true,
        child: SizedBox.expand(),
      ),
    );
    expect(find.text('Does Not Report to the Chat'), findsOneWidget);
    await tester.tap(find.text('Add to Chat'));
    await tester.pumpAndSettle();
    expect(host.asked.single, {'workspaceId': 'workspace', 'tabId': 'lost'});
    expect(find.byKey(_notice), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the actions of a tab add its Agent and take it out', (
    tester,
  ) async {
    final host = RoomAgentsHost(['one']);
    Future<void> choose(String label) async {
      await tester.tap(find.text('Actions'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(label));
      await tester.pumpAndSettle();
      expect(find.byType(MobileAgentLinkTile), findsNothing);
    }

    await pump(
      tester,
      host,
      Builder(
        builder: (context) => TextButton(
          onPressed: () => showModalBottomSheet<String>(
            context: context,
            builder: (_) =>
                const MobileAgentLinkTile(hostId: 'host', tabId: 'one'),
          ),
          child: const Text('Actions'),
        ),
      ),
    );
    await choose('Add to Chat');
    expect(
      find.text('The Agent reports to the chat from now on.'),
      findsOneWidget,
    );
    await choose('Remove from Chat');
    expect(host.asked.last, {'assignmentId': 'added-one'});
  });

  testWidgets('without access nothing is offered', (tester) async {
    await pump(
      tester,
      null,
      const Column(
        children: [MobileAgentLinkTile(hostId: 'host', tabId: 'one')],
      ),
    );
    expect(find.byType(ListTile), findsNothing);
  });
}
