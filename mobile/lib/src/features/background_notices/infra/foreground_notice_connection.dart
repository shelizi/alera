import 'dart:async';

import 'package:alera_mobile/src/features/background_notices/infra/notice_connection_service.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';

/// Notices of an iPhone. iOS suspends an app shortly after it was left, so
/// there is no service to start: the notices come over the connections of the
/// open app, and what was missed is read when it returns.
///
/// iOS does not say reliably whether the phone is locked. An app that is not
/// on the screen counts as locked, so a message never stays readable there by
/// mistake.
class ForegroundNoticeConnection implements NoticeConnectionService {
  ForegroundNoticeConnection() {
    if (!isSupported) return;
    _lifecycle = AppLifecycleListener(
      onHide: () => _locks.add(true),
      onShow: () => _locks.add(false),
    );
  }

  // Never closed: the app waits for the first screen of a hidden start.
  final _looks = StreamController<void>.broadcast();
  final _locks = StreamController<bool>.broadcast();
  final _screens = StreamController<void>.broadcast();
  AppLifecycleListener? _lifecycle;

  void dispose() => _lifecycle?.dispose();

  @override
  bool get isSupported => defaultTargetPlatform == TargetPlatform.iOS;
  @override
  bool get staysConnected => false;
  @override
  Stream<void> get looks => _looks.stream;
  @override
  Stream<bool> get locks => _locks.stream;
  @override
  Stream<void> get screens => _screens.stream;
  @override
  Future<bool> beganHidden() async => false;
  @override
  Future<bool> enable() async => isSupported;
  @override
  Future<void> disable() async {}
  @override
  Future<void> describe({
    required String channel,
    required String title,
    required String text,
  }) async {}
  @override
  Future<bool> isLocked() async =>
      switch (SchedulerBinding.instance.lifecycleState) {
        AppLifecycleState.resumed || AppLifecycleState.inactive => false,
        _ => true,
      };
  // There is no battery setting to ask for.
  @override
  Future<bool> isUnrestricted() async => true;
  @override
  Future<bool> askUnrestricted() async => false;
  @override
  Future<void> hold(Duration time) async {}
}
