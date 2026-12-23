import 'dart:convert';

import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:logging/logging.dart';
import 'package:shared_preferences/shared_preferences.dart';

const lastOpenedLocationPreferenceKey = 'alera.mobile.lastOpenedLocation';

abstract interface class LastOpenedLocationStore {
  Future<LastOpenedLocation?> load();
  Future<void> save(LastOpenedLocation location);
  Future<void> clear();
}

final class SharedPreferencesLastOpenedLocationStore({this._preferences})
    implements LastOpenedLocationStore {
  static final Logger _logger = Logger('LastOpenedLocationStore');
  SharedPreferencesAsync? _preferences;

  SharedPreferencesAsync _resolvePreferences() =>
      _preferences ??= SharedPreferencesAsync();

  @override
  Future<LastOpenedLocation?> load() async {
    try {
      final encoded = await _resolvePreferences().getString(
        lastOpenedLocationPreferenceKey,
      );
      if (encoded == null || encoded.trim().isEmpty) {
        return null;
      }
      return LastOpenedLocation.tryFromJson(jsonDecode(encoded));
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not load last opened mobile location',
        error,
        stackTrace,
      );
      return null;
    }
  }

  @override
  Future<void> save(LastOpenedLocation location) async {
    try {
      await _resolvePreferences().setString(
        lastOpenedLocationPreferenceKey,
        jsonEncode(location.toJson()),
      );
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not save last opened mobile location',
        error,
        stackTrace,
      );
    }
  }

  @override
  Future<void> clear() async {
    try {
      await _resolvePreferences().remove(lastOpenedLocationPreferenceKey);
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not clear last opened mobile location',
        error,
        stackTrace,
      );
    }
  }
}
