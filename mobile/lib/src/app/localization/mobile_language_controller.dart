import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';
import 'package:shared_preferences/shared_preferences.dart';

const mobileLanguagePreferenceKey = 'alera.mobile.appLanguage';
final _logger = Logger('MobileLanguageController');

abstract interface class MobileLanguagePreferences {
  Future<MobileAppLanguage> load();
  Future<void> save(MobileAppLanguage language);
}

final class DeviceMobileLanguagePreferences
    implements MobileLanguagePreferences {
  DeviceMobileLanguagePreferences(this.preferences);
  final SharedPreferencesAsync preferences;

  @override
  Future<MobileAppLanguage> load() async => MobileAppLanguage.decode(
    await preferences.getString(mobileLanguagePreferenceKey),
  );

  @override
  Future<void> save(MobileAppLanguage language) =>
      preferences.setString(mobileLanguagePreferenceKey, language.name);
}

final mobileLanguagePreferencesProvider = Provider<MobileLanguagePreferences>(
  (_) => DeviceMobileLanguagePreferences(SharedPreferencesAsync()),
);

final mobileLanguageControllerProvider =
    AsyncNotifierProvider<MobileLanguageController, MobileAppLanguage>(
      MobileLanguageController.new,
    );

class MobileLanguageController extends AsyncNotifier<MobileAppLanguage> {
  bool _saving = false;
  @override
  Future<MobileAppLanguage> build() async {
    try {
      return await ref.watch(mobileLanguagePreferencesProvider).load();
    } on Object catch (error, stack) {
      _logger.warning(
        'Could not load mobile language preference',
        error,
        stack,
      );
      rethrow;
    }
  }

  /// Do not change the live locale until the device preference is saved.
  /// Concurrent requests cannot finish out of order.
  Future<void> select(MobileAppLanguage language) async {
    if (_saving || state.isLoading || state.value == language) return;
    _saving = true;
    try {
      await ref.read(mobileLanguagePreferencesProvider).save(language);
      if (ref.mounted) state = AsyncData(language);
    } on Object catch (error, stack) {
      _logger.warning(
        'Could not save mobile language preference',
        error,
        stack,
      );
      rethrow;
    } finally {
      _saving = false;
    }
  }
}
