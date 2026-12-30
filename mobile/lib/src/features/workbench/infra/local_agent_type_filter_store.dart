import 'dart:convert';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// Persists the shared Agent type filter selection on mobile devices.
class LocalAgentTypeFilterStore implements AgentTypeFilterStore {
  LocalAgentTypeFilterStore({SharedPreferencesAsync? preferences})
    : _given = preferences;

  static const String storageKey = 'alera.agentTypeFilter';

  final SharedPreferencesAsync? _given;
  SharedPreferencesAsync? _preferences;

  SharedPreferencesAsync _resolvePreferences() =>
      _preferences ??= _given ?? SharedPreferencesAsync();

  @override
  Future<Set<String>> load() async {
    try {
      final encoded = await _resolvePreferences().getString(storageKey);
      if (encoded == null || encoded.isEmpty) return const <String>{};
      final decoded = jsonDecode(encoded);
      return decoded is List
          ? decoded.whereType<String>().toSet()
          : const <String>{};
    } on Object {
      return const <String>{};
    }
  }

  @override
  Future<void> save(Set<String> keys) async {
    try {
      final sorted = keys.toList()..sort();
      await _resolvePreferences().setString(storageKey, jsonEncode(sorted));
    } on Object {
      // Unwritable preference storage must not block filtering.
    }
  }
}
