import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/agent_presence_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_tab_session.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/direct_runtime_gateway.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';

const _host = 'multi-tab-host';
const _workspace = 'workspace';
const _tabs = ['terminal-1', 'agent-1'];
final _first = terminalSessionControllerProvider(_host, _tabs[0]);
final _second = terminalSessionControllerProvider(_host, _tabs[1]);
final _tabList = tabsControllerProvider(_host, _workspace);
final _presence = agentPresenceControllerProvider(_host);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('One missed foreground reply preserves both live attachments', () async {
    var probes = 0;
    final gateway = await DirectRuntimeGateway.start(
      response: (request, connection) {
        if (request['type'] == 'mobile.status.get' && ++probes == 1) {
          return null;
        }
        return _response(request, connection);
      },
    );
    addTearDown(gateway.dispose);
    final lifecycle = ControlledAppLifecycle(AppLifecycleState.resumed);
    final container = await _container(gateway.endpoint, lifecycle);
    final initial = await Future.wait([
      container.read(_first.future),
      container.read(_second.future),
    ]);
    final firstNotifier = container.read(_first.notifier);
    final revision = firstNotifier.inputAttachmentRevision;
    lifecycle.setLifecycleState(AppLifecycleState.paused);
    lifecycle.setLifecycleState(AppLifecycleState.resumed);
    await _until(() => probes == 2);
    await Future<void>.delayed(const Duration(milliseconds: 300));
    expect(gateway.sockets, hasLength(1));
    expect(_count(gateway, 'terminal.attach'), 2);
    expect(container.read(_first).requireValue, same(initial[0]));
    expect(container.read(_second).requireValue, same(initial[1]));
    expect(firstNotifier.inputAttachmentRevision, revision);

    // Explicit retry of a view on a healthy authenticated Host does not
    // disconnect the other tab or repeat authentication.
    await firstNotifier.reconnect();
    expect(gateway.sockets, hasLength(1));
    expect(_count(gateway, 'terminal.attach'), 3);
    expect(container.read(_second).requireValue, same(initial[1]));
    expect(firstNotifier.inputAttachmentRevision, isNot(revision));
  });

  test(
    'Socket loss restores both PTYs and refreshes Agent presence once',
    () async {
      final secondHello = Completer<void>();
      final resumeHello = Completer<void>();
      final gateway = await DirectRuntimeGateway.start(
        response: (request, connection) async {
          if (connection == 2 && request['type'] == 'mobile.hello') {
            if (!secondHello.isCompleted) secondHello.complete();
            await resumeHello.future;
          }
          return _response(request, connection);
        },
      );
      addTearDown(gateway.dispose);
      final container = await _container(
        gateway.endpoint,
        ControlledAppLifecycle(AppLifecycleState.resumed),
      );
      final before = await Future.wait([
        container.read(_first.future),
        container.read(_second.future),
      ]);
      expect(
        (await container.read(_tabList.future)).map((tab) => tab.id),
        _tabs,
      );
      expect((await container.read(_presence.future)).single.state, 'working');
      final firstNotifier = container.read(_first.notifier);
      final revision = firstNotifier.inputAttachmentRevision!;
      await gateway.closeSocket(0);
      await secondHello.future.timeout(const Duration(seconds: 12));
      try {
        expect(firstNotifier.inputAttachmentRevision, isNull);
        await expectLater(firstNotifier.write([13]), throwsStateError);
        await expectLater(
          firstNotifier.pasteText('old prompt'),
          throwsStateError,
        );
        expect(_count(gateway, 'terminal.write'), 0);
      } finally {
        resumeHello.complete();
      }
      await _until(
        () =>
            _recovered(container, _first, before[0]) &&
            _recovered(container, _second, before[1]) &&
            container.read(_presence).asData?.value.single.state == 'done' &&
            container.read(_tabList).asData?.value.length == 2,
      );
      final after = [
        container.read(_first).requireValue,
        container.read(_second).requireValue,
      ];
      for (var i = 0; i < 2; i++) {
        expect(after[i].sessionId, before[i].sessionId);
        expect(after[i].created, isFalse);
        expect(utf8.decode(after[i].takeSnapshot()), '${_tabs[i]} history 2');
      }
      expect(gateway.sockets, hasLength(2));
      expect(_count(gateway, 'mobile.hello'), 2);
      expect(_count(gateway, 'terminal.attach'), 4);
      expect(_count(gateway, 'terminal.create'), 0);
      expect(_count(gateway, 'terminal.restart'), 0);
      await expectLater(
        firstNotifier.writeShortcut([13], revision: revision),
        throwsStateError,
      );
      expect(_count(gateway, 'terminal.write'), 0);
    },
  );

  test(
    'Tabs opened while Host is offline attach automatically after recovery',
    () async {
      final reservation = await HttpServer.bind(
        InternetAddress.loopbackIPv4,
        0,
      );
      final port = reservation.port;
      await reservation.close(force: true);
      final container = await _container(
        'ws://127.0.0.1:$port',
        ControlledAppLifecycle(AppLifecycleState.resumed),
        includeMetadata: false,
      );
      await Future.wait([
        expectLater(container.read(_first.future), throwsA(anything)),
        expectLater(container.read(_second.future), throwsA(anything)),
      ]);
      final gateway = await DirectRuntimeGateway.start(
        port: port,
        response: _response,
      );
      addTearDown(gateway.dispose);
      await _until(
        () =>
            container.read(_first).asData != null &&
            container.read(_second).asData != null,
      );
      expect(
        container.read(_first).requireValue.sessionId,
        'session-terminal-1',
      );
      expect(container.read(_second).requireValue.sessionId, 'session-agent-1');
      expect(gateway.sockets, hasLength(1));
      expect(_count(gateway, 'terminal.attach'), 2);
    },
  );
}

Map<String, Object?> _tab(String id) => {
  'id': id,
  'workspaceId': _workspace,
  'kind': 'terminal',
  'title': id,
  'payload': {'terminalSessionId': 'session-$id'},
};

Object? _response(Map<String, Object?> request, int connection) {
  switch (request['type']) {
    case 'terminal.attach':
      final payload = request['payload'] as Map;
      final id = payload['tabId'] as String;
      return {
        'tab': _tab(id),
        'attachment': {
          'sessionId': 'session-$id',
          'running': true,
          'created': false,
          'snapshotCols': 80,
          'snapshotRows': 24,
          'snapshotBase64': base64Encode(
            utf8.encode('$id history $connection'),
          ),
        },
      };
    case 'tab.list':
      return [for (final id in _tabs) _tab(id)];
    case 'agentPresence.list':
      return [
        {
          'handle': 'session-agent-1',
          'workspaceId': _workspace,
          'tabId': 'agent-1',
          'agentType': 'codex',
          'agentState': connection == 1 ? 'working' : 'done',
        },
      ];
    default:
      return <String, Object?>{};
  }
}

int _count(DirectRuntimeGateway gateway, String type) =>
    gateway.requests.where((request) => request['type'] == type).length;

bool _recovered(
  ProviderContainer container,
  TerminalSessionControllerProvider provider,
  TerminalTabSession previous,
) {
  final state = container.read(provider);
  return state.asData != null && !identical(state.requireValue, previous);
}

Future<ProviderContainer> _container(
  String endpoint,
  ControlledAppLifecycle lifecycle, {
  bool includeMetadata = true,
}) async {
  final repository = MemoryHostRepository();
  await repository.savePairedHost(
    PairedHostProfile(
      id: _host,
      displayName: 'Multi-tab Host',
      endpoint: endpoint,
      runtimeId: _host,
      deviceId: 'test-device',
      pairedAt: DateTime.now().toUtc(),
    ),
    'test-token',
  );
  final container = ProviderContainer(
    overrides: [
      hostRepositoryProvider.overrideWithValue(repository),
      cloudAccountRepositoryProvider.overrideWithValue(
        MemoryCloudAccountRepository(),
      ),
      appLifecycleControllerProvider.overrideWith(() => lifecycle),
      hostConnectionControllerProvider(_host).overrideWith(
        () => HostConnectionController(
          timing: const HostConnectionTiming(probeInterval: Duration(hours: 1)),
        ),
      ),
    ],
  );
  addTearDown(container.dispose);
  final first = container.listen(_first, (_, _) {});
  final second = container.listen(_second, (_, _) {});
  addTearDown(first.close);
  addTearDown(second.close);
  if (includeMetadata) {
    final tabs = container.listen(_tabList, (_, _) {});
    final presence = container.listen(_presence, (_, _) {});
    addTearDown(tabs.close);
    addTearDown(presence.close);
  }
  return container;
}

Future<void> _until(bool Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 18));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      throw TimeoutException('Condition was not reached.');
    }
    await Future<void>.delayed(const Duration(milliseconds: 10));
  }
}
