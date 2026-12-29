import 'dart:convert';

import 'package:alera_mobile/src/features/background_notices/domain/background_notice_settings.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// The choices of the user, and the last notice each Host told this phone.
abstract interface class BackgroundNoticeStore {
  Future<BackgroundNoticeSettings> settings();
  Future<void> saveSettings(BackgroundNoticeSettings settings);
  Future<int?> told(String hostId);
  Future<void> saveTold(String hostId, int? sequence);
}

class DeviceBackgroundNoticeStore implements BackgroundNoticeStore {
  DeviceBackgroundNoticeStore([SharedPreferencesAsync? preferences])
    : _given = preferences;

  static const _settings = 'alera.mobile.backgroundNotices';
  static String _told(String hostId) => 'alera.mobile.noticesTold.$hostId';

  final SharedPreferencesAsync? _given;
  late final _preferences = _given ?? SharedPreferencesAsync();

  @override
  Future<BackgroundNoticeSettings> settings() async {
    final raw = await _preferences.getString(_settings);
    if (raw == null) return const BackgroundNoticeSettings();
    try {
      if (jsonDecode(raw) case final Map<String, Object?> json) {
        return BackgroundNoticeSettings.fromJson(json);
      }
    } on FormatException {
      // Unreadable choices never turn a connection on.
    }
    return const BackgroundNoticeSettings();
  }

  @override
  Future<void> saveSettings(BackgroundNoticeSettings settings) =>
      _preferences.setString(_settings, jsonEncode(settings.toJson()));

  @override
  Future<int?> told(String hostId) => _preferences.getInt(_told(hostId));

  @override
  Future<void> saveTold(String hostId, int? sequence) => sequence == null
      ? _preferences.remove(_told(hostId))
      : _preferences.setInt(_told(hostId), sequence);
}
