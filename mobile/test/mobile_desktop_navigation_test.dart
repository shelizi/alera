import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/desktop_file_navigation_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const file = MobileWorkspaceDirectoryEntry(
  name: 'main.rs',
  relativePath: 'src/main.rs',
  isDirectory: false,
  sizeBytes: 12,
);
const requestId = '01234567-89ab-4def-8123-456789abcdef';
const window = 'native-123-456';
const classicWindow = '01234567-89ab-4def-8123-456789abcdef';
const target = DesktopNavigationTarget(
  workspaceId: 'ws',
  relativePath: 'src/main.rs',
  windowId: window,
  action: DesktopNavigationAction.open,
);

Map<String, Object?> receiptJson(
  DesktopNavigationTarget target, {
  String status = 'accepted',
}) => {
  'requestId': requestId,
  'workspaceId': target.workspaceId,
  'relativePath': target.relativePath,
  'windowId': target.windowId,
  'action': target.action.wire,
  'status': status,
  'applied': status == 'applied',
  'errorCode': status == 'failed' ? 'ui_disconnected' : null,
};

class _Host {
  late HttpServer server;
  final sockets = <WebSocket>[];
  final calls = <(String, Map<String, Object?>)>[];
  MobileRuntimeClient? client;
  DesktopNavigationTarget? _target;
  bool supported = true;
  bool wrong = false;
  bool closing = false;
  Future<void> open() async {
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        if (closing) return;
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        final type = message['type'] as String;
        final payload = (message['payload'] as Map? ?? {})
            .cast<String, Object?>();
        calls.add((type, payload));
        Map<String, Object?> response = {};
        switch (type) {
          case 'mobile.hello':
            response = {
              'runtimeCapabilities': [
                if (supported) mobileDesktopNavigationCapability,
              ],
            };
          case 'mobile.desktopNavigation.windows':
            response = {
              'windows': [window, classicWindow],
            };
          case 'mobile.desktopNavigation.request':
            _target = DesktopNavigationTarget(
              workspaceId: payload['workspaceId'] as String,
              relativePath: payload['relativePath'] as String,
              windowId: payload['windowId'] as String,
              action: DesktopNavigationAction.values.singleWhere(
                (item) => item.wire == payload['action'],
              ),
            );
            response = receiptJson(_target!);
          case 'mobile.desktopNavigation.status':
            response = receiptJson(_target!, status: 'applied');
            if (wrong) {
              response['windowId'] = 'other';
            }
        }
        if (message['id'] != null && socket.readyState == WebSocket.open) {
          socket.add(
            jsonEncode({'id': message['id'], 'ok': true, 'payload': response}),
          );
        }
      });
    });
  }

  Future<MobileRuntimeClient> connect() async {
    final value = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    await value.authenticate(deviceId: 'phone', deviceToken: 'token');
    client = value;
    return value;
  }

  Future<void> close() async {
    closing = true;
    await client?.dispose();
    for (final socket in sockets) {
      await socket.close();
    }
    await server.close(force: true);
  }
}

class _Client implements MobileRuntimeClient {
  List<String> windows = [];
  final sent = <DesktopNavigationTarget>[];
  int polls = 0;
  int lists = 0;
  Completer<DesktopNavigationReceipt>? pending;
  String status = 'applied';
  @override
  bool get supportsDesktopNavigation => true;
  @override
  Future<List<String>> listDesktopNavigationWindows() async {
    lists++;
    return windows;
  }

  @override
  Future<DesktopNavigationReceipt> requestDesktopNavigation({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required String windowId,
    required DesktopNavigationAction action,
    required bool includeHidden,
  }) async {
    final target = DesktopNavigationTarget(
      workspaceId: workspaceId,
      relativePath: entry.relativePath,
      windowId: windowId,
      action: action,
    );
    sent.add(target);
    return DesktopNavigationReceipt.parse(
      receiptJson(target),
      target,
      initial: true,
    );
  }

  @override
  Future<DesktopNavigationReceipt> pollDesktopNavigation(
    DesktopNavigationReceipt receipt,
  ) async {
    polls++;
    if (pending != null) return pending!.future;
    return DesktopNavigationReceipt.parse(
      receiptJson(receipt.target, status: status),
      receipt.target,
      expectedRequestId: receipt.requestId,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(
  WidgetTester tester,
  _Client client,
  bool Function() current,
) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: DesktopFileNavigationScreen(
          hostId: 'host',
          workspaceId: 'ws',
          entry: file,
          client: client,
          includeHidden: false,
          isCurrent: current,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void main() {
  test('receipt binds request, workspace, file, window, action and real acknowledgment', () {
    final accepted = DesktopNavigationReceipt.parse(
      receiptJson(target),
      target,
      initial: true,
    );
    expect(accepted.pending, isTrue);
    expect(accepted.applied, isFalse);
    final applied = DesktopNavigationReceipt.parse(
      receiptJson(target, status: 'applied'),
      target,
      expectedRequestId: requestId,
    );
    expect(applied.applied, isTrue);
    for (final change in <Map<String, Object?>>[
      {'relativePath': 'other'},
      {'workspaceId': 'other'},
      {'windowId': 'other'},
      {'action': 'reveal_file'},
      {'requestId': 'bad'},
      {'applied': true},
      {'status': 'unknown'},
      {'errorCode': 'ui_timeout'},
    ]) {
      expect(
        () => DesktopNavigationReceipt.parse(
          receiptJson(target)..addAll(change),
          target,
          initial: true,
        ),
        throwsFormatException,
      );
    }
    expect(
      () => DesktopNavigationReceipt.parse(
        receiptJson(target, status: 'applied'),
        target,
        initial: true,
      ),
      throwsFormatException,
    );
    expect(
      () => DesktopNavigationReceipt.parse(
        receiptJson(target, status: 'failed')..['errorCode'] = null,
        target,
      ),
      throwsFormatException,
    );
    expect(parseDesktopNavigationWindows([window, classicWindow]), [
      window,
      classicWindow,
    ]);
    expect(
      () => parseDesktopNavigationWindows([window, window]),
      throwsFormatException,
    );
    expect(
      () => parseDesktopNavigationWindows(['bad\nid']),
      throwsFormatException,
    );
    expect(
      () =>
          parseDesktopNavigationWindows(List.generate(33, (i) => 'window-$i')),
      throwsFormatException,
    );
    expect(canNavigateDesktopFile(file), isTrue);
    expect(
      canNavigateDesktopFile(
        const MobileWorkspaceDirectoryEntry(
          name: 'folder',
          relativePath: 'folder',
          isDirectory: true,
          sizeBytes: 0,
        ),
      ),
      isFalse,
    );
  });

  test('paired WebSocket uses only dedicated navigation endpoints, validates ACK and legacy fallback', () async {
    final host = _Host();
    await host.open();
    addTearDown(host.close);
    final client = await host.connect();
    expect(client.supportsDesktopNavigation, isTrue);
    expect(await client.listDesktopNavigationWindows(), [
      window,
      classicWindow,
    ]);
    final accepted = await client.requestDesktopNavigation(
      workspaceId: 'ws',
      entry: file,
      windowId: window,
      action: DesktopNavigationAction.open,
      includeHidden: false,
    );
    expect(host.calls.last.$1, 'mobile.desktopNavigation.request');
    expect(host.calls.last.$2, {
      'workspaceId': 'ws',
      'relativePath': 'src/main.rs',
      'action': 'open_file',
      'windowId': window,
      'confirmed': true,
      'includeHidden': false,
    });
    expect(accepted.applied, isFalse);
    expect((await client.pollDesktopNavigation(accepted)).applied, isTrue);
    expect(host.calls.last.$2, {'requestId': requestId});
    host.wrong = true;
    await expectLater(
      client.pollDesktopNavigation(accepted),
      throwsFormatException,
    );
    final legacy = _Host()..supported = false;
    await legacy.open();
    addTearDown(legacy.close);
    final old = await legacy.connect();
    expect(old.supportsDesktopNavigation, isFalse);
    await expectLater(
      old.listDesktopNavigationWindows(),
      throwsUnsupportedError,
    );
    expect(
      legacy.calls.where(
        (call) => call.$1.startsWith('mobile.desktopNavigation'),
      ),
      isEmpty,
    );
  });

  testWidgets(
    '320dp window choice is explicit and accepted is not shown as success',
    (tester) async {
      final client = _Client()
        ..windows = [window, classicWindow]
        ..pending = Completer<DesktopNavigationReceipt>();
      await _mount(tester, client, () => true);
      final send = find.byKey(const ValueKey('desktop-navigation-confirm'));
      expect(tester.widget<FilledButton>(send).onPressed, isNull);
      await tap(
        tester,
        find.byKey(const ValueKey('desktop-window-native-123-456')),
      );
      await tap(tester, find.text('Reveal in desktop Explorer'));
      expect(client.sent, isEmpty);
      await tester.tap(send);
      await tester.pump();
      expect(client.sent.length, 1);
      expect(client.sent.single.windowId, window);
      expect(client.sent.single.action, DesktopNavigationAction.reveal);
      expect(find.textContaining('Desktop confirmed'), findsNothing);
      await tester.pump(const Duration(milliseconds: 550));
      expect(client.polls, 1);
      client.pending!.complete(
        DesktopNavigationReceipt.parse(
          receiptJson(client.sent.single, status: 'applied'),
          client.sent.single,
        ),
      );
      await tester.pumpAndSettle();
      expect(
        find.text('Desktop confirmed the file is revealed in Explorer.'),
        findsOneWidget,
      );
      expect(find.text('Send to desktop'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'no window can be refreshed and a late ACK after scope retirement cannot claim success',
    (tester) async {
      final client = _Client()..pending = Completer<DesktopNavigationReceipt>();
      var current = true;
      await _mount(tester, client, () => current);
      expect(
        find.textContaining('No connected Alera desktop window'),
        findsOneWidget,
      );
      client.windows = [classicWindow];
      await tap(tester, find.byTooltip('Refresh desktop windows'));
      final send = find.byKey(const ValueKey('desktop-navigation-confirm'));
      expect(tester.widget<FilledButton>(send).onPressed, isNotNull);
      await tester.tap(send);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 550));
      expect(client.polls, 1);
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      client.pending!.complete(
        DesktopNavigationReceipt.parse(
          receiptJson(client.sent.single, status: 'applied'),
          client.sent.single,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining('Navigation is unconfirmed'), findsOneWidget);
      expect(find.textContaining('Desktop confirmed'), findsNothing);
      expect(find.text('Send to desktop'), findsNothing);
      expect(client.sent.length, 1);
      expect(tester.takeException(), isNull);
    },
  );
}
