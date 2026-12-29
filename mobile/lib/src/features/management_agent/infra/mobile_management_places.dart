import 'package:alera_management/alera_management.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// Where someone was in the chats of one Host, for the next start of the app.
class MobileManagementPlaces implements ManagementPlaceStore {
  MobileManagementPlaces(String chats, {SharedPreferencesAsync? preferences})
    : _key = 'alera.mobile.managementPlaces.$chats',
      _given = preferences;

  final String _key;
  final SharedPreferencesAsync? _given;
  late final _preferences = _given ?? SharedPreferencesAsync();

  @override
  Future<String?> load() async => _preferences.getString(_key);

  @override
  Future<void> save(String places) async =>
      _preferences.setString(_key, places);

  Future<void> remove() async => _preferences.remove(_key);
}
