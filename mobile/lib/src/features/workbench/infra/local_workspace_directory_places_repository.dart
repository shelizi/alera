import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

/// Only workspace-relative directory names are stored, never credentials,
/// listing contents or absolute Host filesystem paths.
bool validWorkspaceDirectoryPlace(String path) =>
    path.isEmpty || (utf8.encode(path).length <= 4096 &&
        path.split('/').every((part) => isSafeMobileWorkspaceFileName(part) &&
            utf8.encode(part).length <= 255));

class WorkspaceDirectoryPlaces {
  WorkspaceDirectoryPlaces({
    String lastDirectory = '',
    Iterable<String> favorites = const [],
    Iterable<String> recent = const [],
    String? lastNestedGitRoot,
  }) : lastDirectory = validWorkspaceDirectoryPlace(lastDirectory) ? lastDirectory : '',
       favorites = _bounded(favorites, favoriteLimit),
       recent = _bounded(recent, recentLimit),
       lastNestedGitRoot = lastNestedGitRoot != null &&
           lastNestedGitRoot.isNotEmpty &&
           validWorkspaceDirectoryPlace(lastNestedGitRoot)
           ? lastNestedGitRoot : null;

  static const favoriteLimit = 20;
  static const recentLimit = 15;

  final String lastDirectory;
  final List<String> favorites;
  final List<String> recent;
  final String? lastNestedGitRoot;

  static List<String> _bounded(Iterable<String> items, int limit) {
    final unique = <String>{};
    for (final item in items) {
      if (item.isEmpty || !validWorkspaceDirectoryPlace(item)) continue;
      unique.add(item);
      if (unique.length == limit) break;
    }
    return List.unmodifiable(unique);
  }

  WorkspaceDirectoryPlaces visit(String path) {
    if (!validWorkspaceDirectoryPlace(path)) return this;
    return WorkspaceDirectoryPlaces(
      lastDirectory: path, favorites: favorites,
      recent: [if (path.isNotEmpty) path, ...recent],
      lastNestedGitRoot: lastNestedGitRoot,
    );
  }

  WorkspaceDirectoryPlaces toggleFavorite(String path) {
    if (path.isEmpty || !validWorkspaceDirectoryPlace(path)) return this;
    if (favorites.contains(path)) {
      return WorkspaceDirectoryPlaces(lastDirectory: lastDirectory,
          favorites: favorites.where((entry) => entry != path), recent: recent,
          lastNestedGitRoot: lastNestedGitRoot);
    }
    if (favorites.length >= favoriteLimit) return this;
    return WorkspaceDirectoryPlaces(lastDirectory: lastDirectory,
        favorites: [...favorites, path], recent: recent,
        lastNestedGitRoot: lastNestedGitRoot);
  }

  WorkspaceDirectoryPlaces removeRecent(String path) => WorkspaceDirectoryPlaces(
    lastDirectory: lastDirectory, favorites: favorites,
    recent: recent.where((entry) => entry != path),
    lastNestedGitRoot: lastNestedGitRoot,
  );

  WorkspaceDirectoryPlaces clearRecent() =>
      WorkspaceDirectoryPlaces(lastDirectory: lastDirectory, favorites: favorites,
          lastNestedGitRoot: lastNestedGitRoot);

  WorkspaceDirectoryPlaces selectNestedGitRoot(String? path) {
    if (path != null && (path.isEmpty || !validWorkspaceDirectoryPlace(path))) {
      return this;
    }
    return WorkspaceDirectoryPlaces(lastDirectory: lastDirectory, favorites: favorites,
        recent: recent, lastNestedGitRoot: path);
  }

  Map<String, Object?> toJson() => {
    'version': 1, 'lastDirectory': lastDirectory,
    'favorites': favorites, 'recent': recent,
    if (lastNestedGitRoot != null) 'lastNestedGitRoot': lastNestedGitRoot,
  };

  static WorkspaceDirectoryPlaces fromJson(Object? raw) {
    if (raw is! Map || raw['version'] != 1) return WorkspaceDirectoryPlaces();
    return WorkspaceDirectoryPlaces(
      lastDirectory: raw['lastDirectory'] is String ? raw['lastDirectory'] as String : '',
      favorites: raw['favorites'] is List ? (raw['favorites'] as List).whereType<String>() : const [],
      recent: raw['recent'] is List ? (raw['recent'] as List).whereType<String>() : const [],
      lastNestedGitRoot: raw['lastNestedGitRoot'] is String ? raw['lastNestedGitRoot'] as String : null,
    );
  }
}

class LocalWorkspaceDirectoryPlacesRepository {
  LocalWorkspaceDirectoryPlacesRepository({
    required String hostId,
    required String workspaceId,
    FlutterSecureStorage? storage,
  }) : _storage = storage ?? const FlutterSecureStorage(),
       _key = 'alera.mobile.directoryPlaces.v1.${sha256.convert(utf8.encode(jsonEncode([hostId, workspaceId])))}';

  final FlutterSecureStorage _storage;
  final String _key;
  static Future<void>? _tail;

  // Serialize read/modify/write across screens, not just one route.
  // Release the queue after the last transaction, rather than retaining a
  // settled Future tied to a previous screen or test's async zone.
  Future<T> _transaction<T>(Future<T> Function() action) {
    final previous = _tail;
    final done = Completer<void>();
    _tail = done.future;
    Future<T> run() async {
      try {
        if (previous != null) await previous;
        return await action();
      } finally {
        if (identical(_tail, done.future)) _tail = null;
        done.complete();
      }
    }
    return run();
  }

  Future<WorkspaceDirectoryPlaces> _read() async {
    final raw = await _storage.read(key: _key);
    if (raw == null || raw.length > 512 * 1024) return WorkspaceDirectoryPlaces();
    try {
      return WorkspaceDirectoryPlaces.fromJson(jsonDecode(raw));
    } on FormatException {
      return WorkspaceDirectoryPlaces();
    }
  }

  Future<WorkspaceDirectoryPlaces> load() => _transaction(_read);

  Future<WorkspaceDirectoryPlaces> update(
    WorkspaceDirectoryPlaces Function(WorkspaceDirectoryPlaces) change,
  ) => _transaction(() async {
    final current = await _read();
    final next = change(current);
    final encoded = jsonEncode(next.toJson());
    if (encoded != jsonEncode(current.toJson())) {
      await _storage.write(key: _key, value: encoded);
    }
    return next;
  });
}
