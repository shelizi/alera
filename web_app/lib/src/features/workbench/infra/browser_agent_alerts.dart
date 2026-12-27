import 'dart:async';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

import 'package:alera_web/src/features/workbench/domain/agent_alert.dart';
import 'package:web/web.dart' as web;

/// System notifications, the badge of the installed app, and the page title.
/// They only work while the page is open.
class BrowserAgentAlerts implements AgentAlertPort {
  BrowserAgentAlerts() {
    // Nobody updates the badge once the page is gone.
    web.window.addEventListener(
      'pagehide',
      ((web.Event _) => _showBadge(0)).toJS,
    );
  }

  static const _choiceKey = 'alera.web.alerts.v1';
  static const _title = 'Alera Web';

  @override
  String? readChoice() => web.window.localStorage.getItem(_choiceKey);

  @override
  void writeChoice(String choice) =>
      web.window.localStorage.setItem(_choiceKey, choice);

  @override
  bool get isWatched =>
      web.document.visibilityState == 'visible' && web.document.hasFocus();

  static bool get _isSupported => globalContext.has('Notification');

  @override
  bool get isAllowed =>
      _isSupported && web.Notification.permission == 'granted';

  @override
  Future<bool> requestPermission() async {
    if (!_isSupported) return false;
    final answer = await web.Notification.requestPermission().toDart;
    return answer.toDart == 'granted';
  }

  @override
  bool show(AgentAlert alert, {required void Function() onOpen}) {
    if (!isAllowed) return false;
    try {
      final shown = web.Notification(
        alert.title,
        web.NotificationOptions(
          body: alert.body,
          icon: 'icons/Icon-192.png',
          // A newer alert about the same Agent replaces the older one.
          tag: 'alera.${alert.address.tabId}',
        ),
      );
      shown.onclick = ((web.Event _) {
        web.window.focus();
        shown.close();
        onOpen();
      }).toJS;
      return true;
    } on Object {
      // Phones only take them from a service worker, which this app has not.
      return false;
    }
  }

  @override
  void showCount(int count) {
    web.document.title = count > 0 ? '($count) $_title' : _title;
    _showBadge(count);
  }

  /// Browsers without installed apps have no badge, and some refuse it for a
  /// page that is not installed.
  static void _showBadge(int count) {
    final navigator = web.window.navigator;
    if (!navigator.has('setAppBadge')) return;
    unawaited(
      navigator.setAppBadge(count).toDart.then((_) {}, onError: (Object _) {}),
    );
  }
}
