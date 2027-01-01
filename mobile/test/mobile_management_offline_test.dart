import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_offline.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

final _host = PairedHostProfile(
  id: 'host-1',
  displayName: 'Desk',
  endpoint: 'ws://localhost',
  runtimeId: 'runtime',
  deviceId: 'phone',
  pairedAt: DateTime.utc(2026),
);

class _Failing extends HostConnectionController {
  _Failing(this.failure);
  final Object failure;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => throw failure;
}

MobileManagementScope _scope({bool refused = false}) => (
  access: null,
  connected: false,
  active: true,
  connection: Object(),
  client: ManagementAgentClient.mobile((type, payload, timeout) async => null),
  roomChanges: null,
  sessionChanges: null,
  botChanges: const Stream<String?>.empty(),
  agentChanges: null,
  checking: false,
  refused: refused,
  message: 'Checking management access...',
  refresh: () {},
);

ManagementSessionMemory _waiting() =>
    ManagementSessionMemory()
      ..roomOutgoing.add(
        ManagementRoomOutgoing(
          id: 'one',
          text: 'Run the tests',
          projectId: 'project-1',
          sentAt: DateTime.utc(2026),
        )..waiting = true,
      );

Future<void> _pump(
  WidgetTester tester,
  ManagementSessionMemory memory, {
  Object failure = const HostUnreachableException(),
  bool refused = false,
}) async {
  await tester.pumpWidget(
    ProviderScope(
      retry: (_, _) => null,
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Failing(failure),
        ),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: MobileManagementOffline(
            host: _host,
            memory: memory,
            scope: _scope(refused: refused),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('waiting messages can be changed and cancelled offline', (
    tester,
  ) async {
    final memory = _waiting();
    await _pump(tester, memory);
    expect(
      find.text(
        'Offline. These messages wait until the computer is reachable.',
      ),
      findsOneWidget,
    );
    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('management-offline-edit')),
      'Run them tomorrow',
    );
    await tester.pump();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(memory.roomOutgoing.single.text, 'Run them tomorrow');
    expect(memory.roomOutgoing.single.id, 'one');
    expect(memory.roomOutgoing.single.waiting, isTrue);

    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(memory.roomOutgoing, isEmpty);
    expect(find.text('Run them tomorrow'), findsNothing);
  });

  testWidgets('a phone the Host refused shows nothing that was kept', (
    tester,
  ) async {
    await _pump(tester, _waiting(), refused: true);
    expect(find.text('Run the tests'), findsNothing);
  });

  testWidgets('a connection refused for another reason shows nothing kept', (
    tester,
  ) async {
    await _pump(
      tester,
      _waiting(),
      failure: StateError('Authentication required.'),
    );
    expect(find.text('Run the tests'), findsNothing);
  });
}
