import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/features/account/application/account_devices_controller.dart';
import 'package:alera/src/features/account/application/alera_account_providers.dart';
import 'package:alera/src/features/account/domain/alera_account_status.dart';
import 'package:alera/src/features/account/infra/runtime_alera_account_repository.dart';
import 'package:alera/src/features/account/presentation/account_device_approval_watch.dart';
import 'package:alera/src/features/account/presentation/account_devices_group.dart';
import 'package:alera/src/features/app_window/application/app_window_providers.dart';
import 'package:alera/src/features/app_window/domain/app_foreground.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late _FakeHost host;
  setUp(() => host = _FakeHost());

  Future<void> show(WidgetTester tester, {bool enabled = true}) async {
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          aleraAccountRepositoryProvider.overrideWithValue(
            RuntimeAleraAccountRepository(host),
          ),
          aleraAccountStatusProvider.overrideWith(
            (_) => Stream.value(_status(enabled: enabled)),
          ),
          appForegroundProvider.overrideWithValue(const AlwaysForeground()),
        ],
        child: MaterialApp(
          theme: aleraDarkTheme,
          home: const AccountDeviceApprovalWatch(
            child: Scaffold(body: AccountDevicesGroup()),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('asks once about a new device and approves it', (tester) async {
    await show(tester);
    expect(find.text('Approve Device'), findsOneWidget);
    expect(find.textContaining('Browser: Alera Web'), findsOneWidget);
    await tester.tap(find.text('Later'));
    await tester.pumpAndSettle();
    await tester.pump(accountDevicesInterval);
    await tester.pumpAndSettle();
    expect(find.text('Approve Device'), findsNothing);
    expect(
      find.textContaining('Browser · Waiting for approval'),
      findsOneWidget,
    );
    expect(find.textContaining('IP: 203.0.113.10'), findsOneWidget);
    expect(find.textContaining('Added: 2026-'), findsOneWidget);
    expect(find.textContaining('Last connected: 2026-'), findsOneWidget);
    expect(
      find.textContaining(
        'IP: Unknown · Added: Unknown · Last connected: Unknown',
      ),
      findsOneWidget,
    );

    await tester.tap(find.text('Approve'));
    await tester.pumpAndSettle();
    expect(find.textContaining('IP: 203.0.113.10'), findsWidgets);
    await tester.tap(find.widgetWithText(FilledButton, 'Approve').last);
    await tester.pumpAndSettle();
    expect(host.changes.single['value'], 'key');
    expect(find.textContaining('Browser · Approved'), findsOneWidget);
    // This desktop cannot turn itself off, and no desktop can be removed.
    expect(find.textContaining('Desktop · This desktop'), findsOneWidget);
    expect(find.text('Turn Off Access'), findsOneWidget);
    expect(find.text('Remove'), findsOneWidget);
  });

  testWidgets('a desktop that waits for approval only shows its own key', (
    tester,
  ) async {
    host.approved = false;
    await show(tester);
    expect(find.text('This Desktop Needs Approval'), findsOneWidget);
    expect(find.textContaining('own-fingerprint'), findsOneWidget);
    expect(find.text('Approve'), findsNothing);
  });

  testWidgets('does not ask the server while the private cloud is off', (
    tester,
  ) async {
    await show(tester, enabled: false);
    await tester.pump(accountDevicesInterval * 2);
    expect(host.lists, 0);
  });
}

AleraAccountStatus _status({required bool enabled}) => .fromRuntime(
  accountStatus: <String, Object?>{
    'connected': true,
    'account': const <String, Object?>{'accountId': 'account'},
    'activeOrigin': 'https://private.example.test',
    'nextStartOrigin': 'https://private.example.test',
    'cloudEnabled': enabled,
  },
  runtimeSettings: const <String, Object?>{},
);

final class _FakeHost implements RuntimeHostClient {
  bool approved = true;
  bool browserApproved = false;
  int lists = 0;
  final List<Map<String, Object?>> changes = <Map<String, Object?>>[];

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]) async {
    if (type == 'account.devices.change') {
      changes.add(payload);
      browserApproved = true;
      return const <String, Object?>{};
    }
    lists++;
    return <String, Object?>{
      'approved': approved,
      'runtimeId': 'runtime',
      'fingerprint': 'own-fingerprint',
      'devices': <Object?>[
        if (approved) ...<Object?>[
          const <String, Object?>{
            'kind': 'runtime',
            'id': 'runtime',
            'name': 'Office',
            'approved': true,
            'online': true,
            'publicKey': 'own',
            'fingerprint': 'own-fingerprint',
          },
          <String, Object?>{
            'kind': 'mobile',
            'id': 'web-1',
            'name': 'Alera Web',
            'platform': 'web',
            'approved': browserApproved,
            'createdAt': '2026-12-30T01:02:00Z',
            'lastSeenAt': '2026-12-30T02:03:00Z',
            'lastIp': '203.0.113.10',
            'publicKey': 'key',
            'fingerprint': 'cd',
          },
        ],
      ],
    };
  }
}
