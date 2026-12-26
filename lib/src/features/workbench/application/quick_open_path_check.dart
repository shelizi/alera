import 'dart:async';
import 'dart:io';

import 'package:alera/src/features/workbench/domain/quick_open_absolute_path.dart';
import 'package:path/path.dart' as p;

enum QuickOpenPathStatus { checking, file, folder, missing }

/// Looks up the full path typed into Quick Open. An answer for an earlier
/// query is dropped, and an accept during the lookup waits for its answer.
class QuickOpenPathCheck({
  required final Future<FileSystemEntityType> Function(String path) entityType,
  required final void Function() onChanged,
  required final void Function(String path) onOpen,
  // Long enough to skip the partial paths of someone who types.
  final Duration delay = const Duration(milliseconds: 120),
  final p.Context? pathContext,
}) {
  String? _path;
  QuickOpenPathStatus _status = .checking;
  bool _openWhenChecked = false;
  bool _opened = false;
  Timer? _timer;

  String? get path => _path;
  QuickOpenPathStatus get status => _status;

  /// Returns whether [query] is a full path rather than a file search.
  bool update(String query) {
    final path = quickOpenAbsolutePath(query, pathContext: pathContext);
    if (path != _path) {
      _timer?.cancel();
      _path = path;
      _status = .checking;
      _openWhenChecked = false;
      if (path != null) {
        _timer = Timer(delay, () => unawaited(_check(path)));
      }
    }
    return path != null;
  }

  void accept() {
    final path = _path;
    if (path == null || _opened) {
      return;
    }
    switch (_status) {
      case .checking:
        _openWhenChecked = true;
      case .file || .folder:
        _opened = true;
        onOpen(path);
      case .missing:
        break;
    }
  }

  Future<void> _check(String path) async {
    QuickOpenPathStatus status;
    try {
      status = switch (await entityType(path)) {
        FileSystemEntityType.file => .file,
        FileSystemEntityType.directory => .folder,
        _ => .missing,
      };
    } on FileSystemException {
      status = .missing;
    }
    // A path that was left and typed again gets the same answer.
    if (_path != path) {
      return;
    }
    _status = status;
    onChanged();
    if (_openWhenChecked) {
      _openWhenChecked = false;
      accept();
    }
  }

  void dispose() {
    _timer?.cancel();
    _path = null;
  }
}
