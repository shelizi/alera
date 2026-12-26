import 'dart:async';

import 'package:alera/src/features/agent_status/application/agent_status_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/workbench/application/terminal_agent_identity_sync.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_change_coalescer.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('lists terminals again only when an Agent may have changed', () async {
    final client = _Host();
    final coalescer = RuntimeChangeCoalescer(
      debounce: Duration.zero,
      maxDelay: Duration.zero,
    );
    final container = ProviderContainer(
      overrides: [
        runtimeHostClientProvider.overrideWithValue(client),
        runtimeChangeCoalescerProvider.overrideWithValue(coalescer),
      ],
    );
    addTearDown(() async {
      container.dispose();
      coalescer.dispose();
      await client.events.close();
    });
    Future<void> emit(String name, [Map<String, Object?> payload = const {}]) {
      client.events.add(RuntimeHostEvent(name, payload));
      return Future<void>.delayed(Duration.zero);
    }

    AgentType? agent() =>
        container.read(terminalAgentIdentitiesProvider)['s']?.agentType;

    final sync = container.listen(terminalAgentIdentitySyncProvider, (_, _) {});
    await Future<void>.delayed(Duration.zero);
    expect(client.requests, ['orchestration.terminals']);
    expect(agent(), AgentType.claude);
    // Display data must never look like a live status.
    expect(container.read(agentStatusControllerProvider), isEmpty);

    await emit('agentPresenceChanged', {
      'changes': [
        {'terminalSessionId': 's', 'state': 'working'},
      ],
    });
    expect(client.requests, hasLength(1));

    client.agentType = 'codex';
    await emit('agentPresenceChanged');
    expect(client.requests, hasLength(2));
    expect(agent(), AgentType.codex);

    client.agentType = null;
    await emit('agentPresenceChanged', {
      'changes': [
        {'terminalSessionId': 's', 'removed': true},
      ],
    });
    expect(client.requests, hasLength(3));
    expect(agent(), isNull);

    client.agentType = 'claude';
    await emit(aleraRuntimeHostConnectedEvent);
    expect(agent(), AgentType.claude);
    client.fails = true;
    await emit(aleraRuntimeHostConnectedEvent);
    expect(agent(), AgentType.claude);

    sync.close();
    await container.pump();
    final count = client.requests.length;
    await emit('agentPresenceChanged');
    expect(client.requests, hasLength(count));
  });
}

final class _Host implements RuntimeHostClient {
  final events = StreamController<RuntimeHostEvent>.broadcast(sync: true);
  final requests = <String>[];
  String? agentType = 'claude';
  bool fails = false;

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => events.stream;

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    requests.add(type);
    if (fails) throw StateError('unavailable');
    return {
      'items': [
        {
          'handle': 's',
          'workspaceId': 'w',
          'tabId': 't',
          'running': true,
          'displayAgentType': agentType,
        },
      ],
    };
  }
}
