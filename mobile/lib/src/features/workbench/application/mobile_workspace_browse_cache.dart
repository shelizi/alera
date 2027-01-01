import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cache.dart';
import 'package:flutter/widgets.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_workspace_browse_cache.g.dart';

typedef MobileDirectoryScope = (String, String, String, bool);
typedef MobileFilePreviewScope = (String, String, String);

class MobileDirectoryVisit {
  MobileDirectoryVisit(this.source, this.entries, this.offset);
  final WeakReference<Object> source;
  final List<MobileWorkspaceDirectoryEntry> entries;
  double offset;
}

class _TextVisit {
  const _TextVisit(this.source, this.preview);
  final WeakReference<Object> source;
  final MobileWorkspaceTextPreview preview;
}

/// Memory-only, display-only snapshots. A cached entry never supplies an
/// expected SHA or authorizes file operations. No strong Host references.
class MobileWorkspaceBrowseCache {
  static const maxDirectories = 16;
  static const maxDirectoryEntries = 400;
  static const maxPathLength = 4096;
  static const maxDirectoryCodeUnits = 512 * 1024;
  static const maxTextEntries = 8;
  static const maxTextCodeUnits = 512 * 1024;

  final _directories = <MobileDirectoryScope, MobileDirectoryVisit>{};
  final _texts = <MobileFilePreviewScope, _TextVisit>{};
  final filenames = MobileWorkspaceFilenameCache();

  bool _validKey(String host, String workspace, String path) =>
      host.isNotEmpty &&
      host.length <= 512 &&
      workspace.isNotEmpty &&
      workspace.length <= 512 &&
      path.length <= maxPathLength;

  int _directoryCost(MobileDirectoryVisit visit) => visit.entries.fold(
    0,
    (sum, entry) => sum + entry.name.length + entry.relativePath.length,
  );

  int get directoryCount => _directories.length;
  int get textCount => _texts.length;

  MobileDirectoryVisit? directory(MobileDirectoryScope key, Object? source) {
    final item = _directories[key];
    if (source == null ||
        item == null ||
        !identical(item.source.target, source)) {
      return null;
    }
    _directories.remove(key);
    _directories[key] = item;
    return item;
  }

  void recordDirectory(
    MobileDirectoryScope key,
    Object source,
    List<MobileWorkspaceDirectoryEntry> entries,
    double offset,
  ) {
    _directories.remove(key);
    if (!_validKey(key.$1, key.$2, key.$3) ||
        entries.length > maxDirectoryEntries ||
        entries.any(
          (entry) =>
              entry.name.length > maxPathLength ||
              entry.relativePath.length > maxPathLength,
        )) {
      return;
    }
    final visit = MobileDirectoryVisit(
      WeakReference(source),
      List.unmodifiable(entries),
      offset.isFinite && offset >= 0 ? offset : 0,
    );
    if (_directoryCost(visit) > maxDirectoryCodeUnits) return;
    _directories[key] = visit;
    while (_directories.length > maxDirectories ||
        _directories.values.fold<int>(
              0,
              (sum, value) => sum + _directoryCost(value),
            ) >
            maxDirectoryCodeUnits) {
      _directories.remove(_directories.keys.first);
    }
  }

  void saveOffset(MobileDirectoryScope key, Object? source, double offset) {
    final item = directory(key, source);
    if (item != null && offset.isFinite && offset >= 0) item.offset = offset;
  }

  MobileWorkspaceTextPreview? text(MobileFilePreviewScope key, Object? source) {
    final item = _texts[key];
    if (source == null ||
        item == null ||
        !identical(item.source.target, source)) {
      return null;
    }
    _texts.remove(key);
    _texts[key] = item;
    return item.preview;
  }

  void recordText(
    MobileFilePreviewScope key,
    Object source,
    MobileWorkspaceTextPreview preview,
  ) {
    _texts.remove(key);
    if (!_validKey(key.$1, key.$2, key.$3) ||
        preview.relativePath != key.$3 ||
        !preview.isText ||
        preview.text.length > maxTextCodeUnits) {
      return;
    }
    _texts[key] = _TextVisit(
      WeakReference(source),
      MobileWorkspaceTextPreview(
        relativePath: preview.relativePath,
        text: preview.text,
        isText: true,
        totalBytes: preview.totalBytes,
        truncated: preview.truncated,
        mimeType: preview.mimeType,
      ),
    );
    while (_texts.length > maxTextEntries ||
        _texts.values.fold<int>(
              0,
              (sum, item) => sum + item.preview.text.length,
            ) >
            maxTextCodeUnits) {
      _texts.remove(_texts.keys.first);
    }
  }

  void forgetHost(String host) {
    // The names are only found again by searching, so all of them may go.
    filenames.clear();
    _directories.removeWhere((key, _) => key.$1 == host);
    _texts.removeWhere((key, _) => key.$1 == host);
  }

  void invalidateWorkspace(String host, String workspace) {
    filenames.invalidateWorkspace(host, workspace);
    _directories.removeWhere((key, _) => key.$1 == host && key.$2 == workspace);
    _texts.removeWhere((key, _) => key.$1 == host && key.$2 == workspace);
  }

  void clear() {
    filenames.clear();
    _directories.clear();
    _texts.clear();
  }
}

@Riverpod(keepAlive: true)
MobileWorkspaceBrowseCache mobileWorkspaceBrowseCache(Ref ref) {
  final cache = MobileWorkspaceBrowseCache();
  final observer = _BrowseMemoryObserver(cache);
  WidgetsBinding.instance.addObserver(observer);
  ref.onDispose(() {
    WidgetsBinding.instance.removeObserver(observer);
    cache.clear();
  });
  return cache;
}

class _BrowseMemoryObserver with WidgetsBindingObserver {
  _BrowseMemoryObserver(this.cache);
  final MobileWorkspaceBrowseCache cache;
  @override
  void didHaveMemoryPressure() => cache.clear();
}
