import 'package:alera_web/src/features/account/domain/web_device_name.dart';
import 'package:web/web.dart' as web;

/// Reads the current browser's label (for example "Chrome・Windows").
String currentBrowserDeviceName() => formatBrowserDeviceName(
  web.window.navigator.userAgent,
  platform: web.window.navigator.platform,
);
