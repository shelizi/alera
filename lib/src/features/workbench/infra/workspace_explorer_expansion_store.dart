import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;

final workspaceExplorerExpansionStoreProvider =
    Provider<WorkspaceExplorerExpansionStore?>(
      (ref) => WorkspaceExplorerExpansionStore(),
    );

/// Device-local UI state only; never reads or writes files in a workspace.
class WorkspaceExplorerExpansionStore {
  WorkspaceExplorerExpansionStore({
    Future<Directory> Function()? supportDirectory,
  }) : _supportDirectory = supportDirectory ?? aleraApplicationSupportDirectory;

  static const _maxBytes = 256 * 1024;
  static const _maxPaths = 4000;
  final Future<Directory> Function() _supportDirectory;
  Future<void> _writes = Future<void>.value();

  static List<String> _identity(Workspace workspace) =>
      [workspace.hostId, workspace.id, workspace.path];

  Future<File> _file(Workspace workspace) async {
    final root = await _supportDirectory();
    final key = sha256.convert(utf8.encode(jsonEncode(_identity(workspace))));
    return File(p.join(root.path, 'explorer-expansion', '$key.json'));
  }

  // Rust's Explorer relative paths use slash-delimited components.
  static bool _safePath(String path) {
    if (path.isEmpty || path.length > 4096 || path.contains('\\') ||
        path.contains(':') || path.contains('\u0000')) {
      return false;
    }
    final parts = path.split('/');
    return parts.length <= 128 &&
        parts.every((part) => part.isNotEmpty && part != '.' && part != '..');
  }

  Future<List<String>?> load(Workspace workspace) async {
    await _writes;
    final file = await _file(workspace);
    if (!await file.exists()) return null;
    if (await file.length() > _maxBytes) return null;
    final data = jsonDecode(await file.readAsString());
    if (data is! Map || data['version'] != 1 ||
        jsonEncode(data['workspace']) != jsonEncode(_identity(workspace))) {
      return null;
    }
    final raw = data['expanded'];
    if (raw is! List || raw.length > _maxPaths) return null;
    return raw.whereType<String>().where(_safePath).toSet().toList();
  }

  Future<void> save(Workspace workspace, Iterable<String> expanded) {
    final paths = expanded.where(_safePath).toSet().toList()..sort();
    final operation = _writes.then((_) async {
      final contents = utf8.encode(jsonEncode({
        'version': 1,
        'workspace': _identity(workspace),
        'expanded': paths,
      }));
      if (paths.length > _maxPaths || contents.length > _maxBytes) {
        throw StateError('Explorer expansion exceeds local state limit');
      }
      final file = await _file(workspace);
      await file.parent.create(recursive: true);
      final temp = File('${file.path}.${pid}.${DateTime.now().microsecondsSinceEpoch}.tmp');
      try {
        await temp.writeAsBytes(contents, flush: true);
        await temp.rename(file.path);
      } finally {
        if (await temp.exists()) await temp.delete();
      }
    });
    // Serialize rapid toggle/switch saves; a failed write must not poison
    // later saves or reads. The returned operation still reports the error.
    _writes = operation.then<void>((_) {}, onError: (Object _, StackTrace __) {});
    return operation;
  }
}
