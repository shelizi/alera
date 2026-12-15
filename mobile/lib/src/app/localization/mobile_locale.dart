import 'package:flutter/widgets.dart';

/// Same persisted names and locale policy as Classic's AppLanguage.
/// Kept independent of Classic's generated settings mapper.
enum MobileAppLanguage {
  system,
  english,
  traditionalChinese,
  simplifiedChinese,
  japanese;

  static MobileAppLanguage decode(String? value) => values.firstWhere(
    (language) => language.name == value,
    orElse: () => system,
  );

  String get nativeName => switch (this) {
    system => 'Follow System',
    english => 'English',
    traditionalChinese => '繁體中文',
    simplifiedChinese => '简体中文',
    japanese => '日本語',
  };

  Locale? get explicitLocale => switch (this) {
    system => null,
    english => const Locale('en'),
    traditionalChinese => const Locale('zh', 'TW'),
    simplifiedChinese => const Locale('zh', 'CN'),
    japanese => const Locale('ja', 'JP'),
  };
}

const mobileSupportedLocales = <Locale>[
  Locale('en'),
  Locale('zh', 'TW'),
  Locale('zh', 'CN'),
  Locale('ja', 'JP'),
];

/// Classic policy: script first, then Chinese region; bare zh is Traditional.
/// Unsupported languages resolve to English.
Locale resolveMobileLocale(MobileAppLanguage language, Locale? systemLocale) {
  if (language.explicitLocale case final locale?) return locale;
  if (systemLocale?.languageCode.toLowerCase() == 'ja') {
    return const Locale('ja', 'JP');
  }
  if (systemLocale?.languageCode.toLowerCase() != 'zh') {
    return const Locale('en');
  }
  switch (systemLocale!.scriptCode?.toLowerCase()) {
    case 'hans':
      return const Locale('zh', 'CN');
    case 'hant':
      return const Locale('zh', 'TW');
  }
  return const {
        'CN',
        'SG',
        'MY',
      }.contains(systemLocale.countryCode?.toUpperCase())
      ? const Locale('zh', 'CN')
      : const Locale('zh', 'TW');
}
