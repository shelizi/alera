import 'package:alera_mobile/remote_client.dart';
import 'package:flutter/widgets.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'web_language.g.dart';

/// Keeps the chosen language in the browser.
abstract interface class WebLanguageStore {
  String? read();
  void write(String language);
}

/// `main` supplies the browser store, which only compiles for the web.
@Riverpod(keepAlive: true)
WebLanguageStore webLanguageStore(Ref ref) =>
    throw UnimplementedError('Override webLanguageStoreProvider.');

@Riverpod(keepAlive: true)
class WebLanguage extends _$WebLanguage {
  @override
  MobileAppLanguage build() =>
      .decode(ref.watch(webLanguageStoreProvider).read());

  void choose(MobileAppLanguage language) {
    state = language;
    ref.read(webLanguageStoreProvider).write(language.name);
  }
}

/// The first language of the browser that Alera speaks.
Locale resolveWebLocale(MobileAppLanguage language, List<Locale>? preferred) {
  for (final locale in preferred ?? const <Locale>[]) {
    if (const {'en', 'ja', 'zh'}.contains(locale.languageCode)) {
      return resolveMobileLocale(language, locale);
    }
  }
  return resolveMobileLocale(language, null);
}
