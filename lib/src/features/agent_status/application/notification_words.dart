import 'dart:ui';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';

/// The words of the app language, for text that is shown outside its widgets.
AleraLocalizations notificationWords(AppLanguage language) {
  return AleraLocalizations(
    resolveAleraLocale(language, PlatformDispatcher.instance.locale),
  );
}
