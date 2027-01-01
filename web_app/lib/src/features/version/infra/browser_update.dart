import 'package:alera_web/src/features/version/application/web_update_ports.dart';
import 'package:web/web.dart' as web;

/// Session storage, apart from the page state, which signing out and every
/// new visit clear.
class BrowserUpdateAttempts implements UpdateAttempts {
  static const _key = 'alera.web.update.tried';

  @override
  String? get tried {
    try {
      return web.window.sessionStorage.getItem(_key);
    } on Object {
      return null;
    }
  }

  @override
  bool keep(String build) {
    try {
      web.window.sessionStorage.setItem(_key, build);
    } on Object {
      return false;
    }
    return tried == build;
  }
}

void reloadPage() => web.window.location.reload();
