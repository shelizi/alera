import 'dart:convert';

import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_search_history.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

/// Search text may contain proprietary source or credentials. Keep it in
/// the phone's existing secure store, never in synced preferences or logs.
class LocalWorkspaceSearchHistoryRepository
    implements MobileWorkspaceSearchHistoryRepository {
  LocalWorkspaceSearchHistoryRepository({
    required String hostId,
    required String workspaceId,
    FlutterSecureStorage? storage,
  }) : _storage = storage ?? const FlutterSecureStorage(),
       _key =
           'alera.mobile.workspaceSearch.v1.${sha256.convert(utf8.encode(jsonEncode([hostId, workspaceId])))}';

  final FlutterSecureStorage _storage;
  final String _key;
  static Future<void> _tail = Future.value();

  // Serialize across instances, including a write started by a screen that
  // has already closed. A failed write does not poison subsequent requests.
  Future<T> _transaction<T>(Future<T> Function() action) {
    final result = _tail.then((_) => action());
    _tail = result.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return result;
  }

  Future<MobileWorkspaceSearchHistory> _read() async {
    final raw = await _storage.read(key: _key);
    // Bound parsing of corrupt or incompatible local data.
    if (raw == null || raw.length > 256 * 1024) {
      return MobileWorkspaceSearchHistory();
    }
    try {
      return MobileWorkspaceSearchHistory.fromJson(jsonDecode(raw));
    } on FormatException {
      return MobileWorkspaceSearchHistory();
    }
  }

  @override
  Future<MobileWorkspaceSearchHistory> load() => _transaction(_read);

  @override
  Future<MobileWorkspaceSearchHistory> update(
    MobileWorkspaceSearchHistory Function(MobileWorkspaceSearchHistory) change,
  ) => _transaction(() async {
    final current = await _read();
    final next = change(current);
    if (next.recent.isEmpty && next.favorites.isEmpty) {
      await _storage.delete(key: _key);
    } else {
      await _storage.write(key: _key, value: jsonEncode(next.toJson()));
    }
    return next;
  });
}
