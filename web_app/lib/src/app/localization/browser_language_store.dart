import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:web/web.dart' as web;

/// Local storage, so the next visit and the sign-in page use it as well.
class BrowserLanguageStore implements WebLanguageStore {
  static const _key = 'alera.web.language.v1';

  @override
  String? read() => web.window.localStorage.getItem(_key);

  @override
  void write(String language) =>
      web.window.localStorage.setItem(_key, language);
}
