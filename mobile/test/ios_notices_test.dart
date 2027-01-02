import 'package:alera_mobile/src/features/background_notices/application/background_notice_providers.dart';
import 'package:alera_mobile/src/features/background_notices/infra/foreground_notice_connection.dart';
import 'package:alera_mobile/src/features/background_notices/presentation/background_notices_screen.dart';
import 'package:alera_mobile/src/features/hosts/application/host_providers.dart';
import 'package:alera_mobile/src/features/push_notifications/application/push_notification_providers.dart';
import 'package:alera_mobile/src/features/push_notifications/infra/mobile_local_notification_service.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'support/fake_notice_phone.dart';
import 'support/memory_host_repository.dart';

void main() {
  final iPhone = TargetPlatformVariant.only(TargetPlatform.iOS);

  test('an iPhone gets the notices of an open app and no service', () {
    TestWidgetsFlutterBinding.ensureInitialized();
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final container = ProviderContainer();
    addTearDown(container.dispose);
    final service = container.read(noticeConnectionServiceProvider);
    expect(service, isA<ForegroundNoticeConnection>());
    expect(service.isSupported, isTrue);
    expect(service.staysConnected, isFalse);
  });

  testWidgets('an app that is not on the screen counts as locked', (
    tester,
  ) async {
    final service = ForegroundNoticeConnection();
    addTearDown(service.dispose);
    final locks = <bool>[];
    final subscription = service.locks.listen(locks.add);
    addTearDown(subscription.cancel);

    void go(AppLifecycleState state) =>
        tester.binding.handleAppLifecycleStateChanged(state);
    go(AppLifecycleState.resumed);
    expect(await service.isLocked(), isFalse);
    go(AppLifecycleState.inactive);
    go(AppLifecycleState.hidden);
    go(AppLifecycleState.paused);
    await tester.pump();
    expect(await service.isLocked(), isTrue);
    expect(locks, [true]);
    go(AppLifecycleState.hidden);
    go(AppLifecycleState.inactive);
    go(AppLifecycleState.resumed);
    await tester.pump();
    expect(locks, [true, false]);
  }, variant: iPhone);

  testWidgets('the screen of an iPhone says what cannot arrive', (
    tester,
  ) async {
    final phone = FakeNoticePhone();
    final service = ForegroundNoticeConnection();
    addTearDown(service.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          noticeConnectionServiceProvider.overrideWithValue(service),
          hostRepositoryProvider.overrideWithValue(MemoryHostRepository()),
          mobileLocalNotificationServiceProvider.overrideWithValue(
            const DisabledMobileLocalNotificationService(),
          ),
          backgroundNoticeStoreProvider.overrideWithValue(phone),
          roomNoticeBoardProvider.overrideWithValue(phone),
        ],
        child: const MaterialApp(home: BackgroundNoticesScreen()),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Notifications'), findsOneWidget);
    expect(find.text('Notify Me'), findsOneWidget);
    expect(find.textContaining('paid Apple developer account'), findsOneWidget);
    expect(find.text('Allow Background Use'), findsNothing);
    expect(find.text('Stay Connected'), findsNothing);
  }, variant: iPhone);
}
