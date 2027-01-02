import 'dart:convert';

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/features/accounts/application/cloud_account_providers.dart';
import 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
import 'package:alera_mobile/src/features/background_notices/application/background_notice_providers.dart';
import 'package:alera_mobile/src/features/background_notices/application/background_notices.dart';
import 'package:alera_mobile/src/features/background_notices/application/host_notice_link.dart';
import 'package:alera_mobile/src/features/background_notices/application/awake_hold.dart';
import 'package:alera_mobile/src/features/background_notices/application/host_notice_feed.dart';
import 'package:alera_mobile/src/features/background_notices/domain/background_notice_settings.dart';
import 'package:alera_mobile/src/features/background_notices/domain/room_notice.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/push_notifications/application/push_notification_providers.dart';
import 'package:alera_mobile/src/features/push_notifications/infra/mobile_local_notification_service.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/widgets.dart' show AppLifecycleState;
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/controlled_app_lifecycle.dart';
import 'support/direct_runtime_gateway.dart';
import 'support/fake_notice_phone.dart';
import 'support/memory_cloud_account_repository.dart';
import 'support/memory_host_repository.dart';
import 'support/relay_runtime_gateway.dart';

/// A Host that keeps a list of notices like the real one.
class NoticeHost {
  final notices = <Map<String, Object?>>[];
  final asked = <Map<String, Object?>>[];
  List<String> capabilities = [mobileRoomNoticesCapability];
  late DirectRuntimeGateway gateway;

  Future<void> start({int port = 0}) async {
    gateway = await DirectRuntimeGateway.start(port: port, response: _answer);
  }

  Object? _answer(Map<String, Object?> request, int _) {
    if (request['type'] == 'mobile.hello') {
      return {'runtimeCapabilities': capabilities};
    }
    if (request['type'] == 'mobile.management.roomNotices') {
      final payload = request['payload']! as Map<String, Object?>;
      asked.add(payload);
      final after = payload['after'] as int? ?? notices.length;
      return {
        'latest': notices.length,
        'items': [...notices.skip(after)],
        'earlier': 0,
      };
    }
    return <String, Object?>{};
  }

  void add(String kind, {bool tell = true}) {
    final sequence = notices.length + 1;
    notices.add({
      'sequence': sequence,
      'kind': kind,
      'messageId': 'message-$sequence',
      'about': 'work-$sequence',
      'authorName': 'Claude',
      'text': 'Text $sequence',
      'settled': false,
    });
    if (!tell) return;
    gateway.sockets.last.add(
      jsonEncode({
        'event': 'roomNoticesChanged',
        'payload': {'latest': sequence},
      }),
    );
  }

  int get open =>
      gateway.sockets.where((socket) => socket.closeCode == null).length;
}

Future<void> until(bool Function() done, {int seconds = 10}) async {
  final waited = Stopwatch()..start();
  while (!done()) {
    if (waited.elapsed.inSeconds >= seconds) fail('It did not happen in time.');
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late NoticeHost desk;
  late FakeNoticePhone phone;

  setUp(() async {
    phone = FakeNoticePhone();
    desk = NoticeHost();
    await desk.start();
  });
  tearDown(() => desk.gateway.dispose());

  Future<(ProviderContainer, ControlledAppLifecycle)> app(
    AppLifecycleState state, {
    String? endpoint,
    RelayCloudFixture? relay,
  }) async {
    final repository = MemoryHostRepository();
    await repository.savePairedHost(
      PairedHostProfile(
        id: 'runtime-1',
        displayName: 'Desk',
        endpoint: endpoint ?? desk.gateway.endpoint,
        runtimeId: 'runtime-1',
        deviceId: 'device-1',
        pairedAt: DateTime.now().toUtc(),
      ),
      'token-1',
    );
    final lifecycle = ControlledAppLifecycle(state);
    final container = ProviderContainer(
      overrides: [
        hostRepositoryProvider.overrideWithValue(repository),
        cloudAccountRepositoryProvider.overrideWithValue(
          MemoryCloudAccountRepository([
            if (relay != null)
              CloudAccountSession(
                account: const CloudAccountProfile(
                  id: 'account-1',
                  email: 'owner@example.com',
                ),
                accessToken: 'access',
                refreshToken: 'refresh',
                accessTokenExpiresAt: DateTime.now().toUtc().add(
                  const Duration(hours: 1),
                ),
              ),
          ]),
        ),
        if (relay != null) ...[
          cloudRelayIdentityRepositoryProvider.overrideWithValue(relay),
          aleraRelayCloudApiProvider.overrideWithValue(relay),
        ],
        appLifecycleControllerProvider.overrideWith(() => lifecycle),
        noticeConnectionServiceProvider.overrideWithValue(phone),
        backgroundNoticeDelayProvider.overrideWithValue(
          const Duration(milliseconds: 200),
        ),
        roomNoticeBoardProvider.overrideWithValue(phone),
        backgroundNoticeStoreProvider.overrideWithValue(phone),
        mobileLocalNotificationServiceProvider.overrideWithValue(
          const DisabledMobileLocalNotificationService(),
        ),
      ],
    );
    addTearDown(container.dispose);
    container.listen(backgroundNoticesProvider, (_, _) {});
    await container.read(backgroundNoticesProvider.future);
    return (container, lifecycle);
  }

  test('is off until the user turns it on, and off again closes it', () async {
    final (container, _) = await app(AppLifecycleState.resumed);
    final notices = container.read(backgroundNoticesProvider.notifier);
    expect(phone.running, isFalse);
    expect(desk.gateway.sockets, isEmpty);

    phone.permits = false;
    expect((await notices.enable()).name, 'notPermitted');
    phone
      ..permits = true
      ..starts = false;
    expect((await notices.enable()).name, 'failed');
    expect(phone.saved.enabled, isFalse);

    // Old news is not told when it is turned on.
    desk.add('done', tell: false);
    phone.starts = true;
    expect((await notices.enable()).name, 'started');
    await until(() => phone.cursors['runtime-1'] == 1);
    expect(phone.posted, isEmpty);
    desk.add('reply');
    await until(() => phone.posted.length == 1);
    expect(phone.posted.single.body, 'Text 2');
    await until(() => phone.status == 'Connected: Desk');

    await notices.disable();
    await until(() => desk.open == 0);
    expect(phone.running, isFalse);
    expect(phone.cursors, isEmpty);
  });

  test('without a screen it connects, catches up and stays quiet about the '
      'rest', () async {
    phone
      ..saved = const BackgroundNoticeSettings(enabled: true)
      ..cursors['runtime-1'] = 1;
    desk
      ..add('done', tell: false)
      ..add('question', tell: false);
    await app(AppLifecycleState.detached);
    await until(() => phone.posted.isNotEmpty);
    expect(phone.posted.single.title, 'Claude is waiting for your answer');
    // Nothing but this list goes over that connection.
    expect(desk.asked.single, {'after': 1, 'only': true});
    expect(phone.cursors['runtime-1'], 2);

    // The connection breaks and something happens before it is back.
    await desk.gateway.closeSocket(0);
    desk.add('failed', tell: false);
    await until(() => phone.posted.length == 2);
    expect(phone.posted.last.title, 'Claude failed');
    expect(desk.open, 1);
  });

  test('the page takes over from the background and gives it back', () async {
    phone.saved = const BackgroundNoticeSettings(enabled: true);
    final (container, lifecycle) = await app(AppLifecycleState.detached);
    final provider = hostConnectionControllerProvider('runtime-1');
    await until(() => desk.asked.length == 1);

    container.listen(provider, (_, _) {});
    lifecycle.setLifecycleState(AppLifecycleState.resumed);
    await until(
      () => container.read(provider).value?.isConnectionUsable ?? false,
    );
    await until(() => desk.asked.length == 2);
    expect(desk.asked.last['only'], isFalse);
    expect(desk.gateway.sockets, hasLength(2));
    await until(() => desk.open == 1);
    desk.add('done');
    await until(() => phone.posted.length == 1);

    lifecycle.setLifecycleState(AppLifecycleState.paused);
    await until(() => desk.asked.last['only'] == true);
    expect(desk.gateway.sockets, hasLength(3));
    await until(() => desk.open == 1);
    desk.add('done');
    await until(() => phone.posted.length == 2);
    expect(
      {for (final shown in phone.posted) shown.intent.messageId},
      {'message-1', 'message-2'},
    );

    lifecycle.setLifecycleState(AppLifecycleState.resumed);
    await until(() => desk.gateway.sockets.length == 4 && desk.open == 1);
    await until(() => desk.asked.last['only'] == false);
  });

  test('through the relay the two never push each other out', () async {
    phone.saved = const BackgroundNoticeSettings(enabled: true);
    final asked = <Object?>[];
    final relay = await RelayRuntimeGateway.start(
      keepsOnlyNewest: true,
      runtimeCapabilities: const [mobileRoomNoticesCapability],
      onRequest: (type, payload) {
        if (type != 'mobile.management.roomNotices') return null;
        asked.add(payload['only']);
        return {'latest': 0, 'items': <Object?>[], 'earlier': 0};
      },
    );
    addTearDown(relay.dispose);
    // Nobody answers at the direct address.
    final unused = await DirectRuntimeGateway.start(response: (_, _) => null);
    final endpoint = unused.endpoint;
    await unused.dispose();
    final (_, lifecycle) = await app(
      AppLifecycleState.detached,
      endpoint: endpoint,
      relay: RelayCloudFixture(relay),
    );
    await until(() => asked.length == 1, seconds: 20);
    lifecycle.setLifecycleState(AppLifecycleState.resumed);
    await until(() => asked.length == 2, seconds: 20);
    lifecycle.setLifecycleState(AppLifecycleState.paused);
    await until(() => asked.length == 3, seconds: 20);
    expect(asked, [true, false, true]);
    expect(relay.sockets, hasLength(3));
    // The relay closed none of them because of a newer one.
    expect(relay.closeCodes, isNot(contains(4001)));

    // One that the relay ends, as it does when a grant expires, comes back.
    await relay.sockets.last.close(4003);
    await until(() => asked.length == 4, seconds: 20);
  });

  test('an iPhone keeps the connection of the pages when it is left and reads '
      'what it missed on its return', () async {
    phone
      ..staysConnected = false
      ..saved = const BackgroundNoticeSettings(enabled: true)
      ..cursors['runtime-1'] = 0;
    final (_, lifecycle) = await app(AppLifecycleState.resumed);
    await until(() => desk.asked.length == 1);
    expect(desk.asked.single['only'], isFalse);

    lifecycle.setLifecycleState(AppLifecycleState.paused);
    // Longer than an Android phone waits before it opens its own connection.
    await Future<void>.delayed(const Duration(milliseconds: 500));
    expect(desk.gateway.sockets, hasLength(1));
    expect(desk.asked, hasLength(1));

    // Nothing told the app about it.
    desk.add('done', tell: false);
    lifecycle.setLifecycleState(AppLifecycleState.resumed);
    await until(() => phone.posted.length == 1);
    expect(phone.posted.single.title, 'Claude finished');
    expect(desk.asked.every((payload) => payload['only'] == false), isTrue);
  });

  test('keeps no connection to a Host without the list', () async {
    phone.saved = const BackgroundNoticeSettings(enabled: true);
    desk.capabilities = [];
    final (container, _) = await app(AppLifecycleState.detached);
    await until(
      () =>
          container
              .read(backgroundNoticesProvider)
              .value!
              .hosts
              .firstOrNull
              ?.status
              .name ==
          'needsUpdate',
    );
    await until(() => desk.open == 0);
    expect(desk.asked, isEmpty);
  });

  test('a lost network is left in peace until the phone asks', () async {
    final opened = <int>[];
    final link = HostNoticeLink(
      hostId: 'host',
      feed: HostNoticeFeed(
        hostId: 'host',
        store: phone,
        receive: (_) async {},
        awake: AwakeHold(phone.hold),
      ),
      shared: _NoPages(),
      open: (_) async {
        opened.add(opened.length);
        throw StateError('no network');
      },
      awake: AwakeHold(phone.hold),
      changed: () {},
      retries: const [Duration(milliseconds: 30), Duration(hours: 1)],
    );
    await link.toBackground();
    await until(() => opened.length == 2);
    await Future<void>.delayed(const Duration(milliseconds: 150));
    expect(opened, hasLength(2));
    await link.look();
    await until(() => opened.length == 4);
    await link.dispose();
  });
}

class _NoPages implements SharedHostConnection {
  @override
  bool get isBusy => false;
  @override
  Future<void> release() async {}
  @override
  void Function() watch(void Function(MobileRuntimeClient? client) changed) =>
      () {};
}
