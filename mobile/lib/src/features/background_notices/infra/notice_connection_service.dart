import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:logging/logging.dart';

/// What the phone offers to tell its user about the group chats.
abstract interface class NoticeConnectionService {
  /// Android and iOS offer notices.
  bool get isSupported;

  /// Only Android keeps the app and its connections alive after it was left.
  bool get staysConnected;

  /// The phone asks to look at the connections. Timers stand still while it
  /// dozes.
  Stream<void> get looks;
  Stream<bool> get locks;

  /// A new screen continues this program, maybe because of a notification.
  Stream<void> get screens;

  /// Whether this program began without a screen.
  Future<bool> beganHidden();
  Future<bool> enable();
  Future<void> disable();
  Future<void> describe({
    required String channel,
    required String title,
    required String text,
  });
  Future<bool> isLocked();
  Future<bool> isUnrestricted();
  Future<bool> askUnrestricted();

  /// Keeps the processor awake for something short. [Duration.zero] ends it.
  Future<void> hold(Duration time);
}

class AndroidNoticeConnectionService implements NoticeConnectionService {
  AndroidNoticeConnectionService() {
    if (!isSupported) return;
    _channel.setMethodCallHandler((call) async {
      switch (call.method) {
        case 'look':
          _looks.add(null);
        case 'locked':
          _locks.add(call.arguments == true);
        case 'screenAttached':
          _screens.add(null);
      }
    });
  }

  static const _channel = MethodChannel('dev.leynier.alera/notice_connection');
  final _looks = StreamController<void>.broadcast();
  final _locks = StreamController<bool>.broadcast();
  final _screens = StreamController<void>.broadcast();

  @override
  bool get isSupported => defaultTargetPlatform == TargetPlatform.android;
  @override
  bool get staysConnected => isSupported;
  @override
  Stream<void> get looks => _looks.stream;
  @override
  Stream<bool> get locks => _locks.stream;
  @override
  Stream<void> get screens => _screens.stream;

  Future<T?> _call<T>(String method, [Object? arguments]) async {
    if (!isSupported) return null;
    try {
      return await _channel.invokeMethod<T>(method, arguments);
    } on MissingPluginException {
      return null;
    } on PlatformException catch (error, stackTrace) {
      Logger('NoticeConnectionService').warning(
        'the background connection did not take $method',
        error,
        stackTrace,
      );
      return null;
    }
  }

  @override
  Future<bool> beganHidden() async => await _call<bool>('beganHidden') ?? false;
  @override
  Future<bool> enable() async => await _call<bool>('enable') ?? false;
  @override
  Future<void> disable() => _call<void>('disable');
  @override
  Future<void> describe({
    required String channel,
    required String title,
    required String text,
  }) => _call<void>('describe', {
    'channel': channel,
    'title': title,
    'text': text,
  });

  /// What is unknown counts as locked, so nothing is shown by mistake.
  @override
  Future<bool> isLocked() async => await _call<bool>('isLocked') ?? true;
  @override
  Future<bool> isUnrestricted() async =>
      await _call<bool>('isUnrestricted') ?? false;
  @override
  Future<bool> askUnrestricted() async =>
      await _call<bool>('askUnrestricted') ?? false;
  @override
  Future<void> hold(Duration time) =>
      _call<void>('hold', {'milliseconds': time.inMilliseconds});
}
