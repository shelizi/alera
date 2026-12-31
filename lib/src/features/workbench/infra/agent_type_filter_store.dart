import 'dart:convert';
import 'dart:io';

import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:path/path.dart' as p;

/// Persists the shared Agent type filter selection in app support storage.
class FileAgentTypeFilterStore implements AgentTypeFilterStore {
  FileAgentTypeFilterStore({Future<Directory> Function()? supportDirectory})
    : _directory = supportDirectory ?? aleraApplicationSupportDirectory;

  static const String fileName = 'agent-type-filter.json';

  final Future<Directory> Function() _directory;

  Future<File> _file() async =>
      File(p.join((await _directory()).path, fileName));

  @override
  Future<Set<String>> load() async {
    try {
      final file = await _file();
      if (!await file.exists()) return const <String>{};
      final decoded = jsonDecode(await file.readAsString());
      if (decoded is! List) return const <String>{};
      return decoded.whereType<String>().toSet();
    } on Object {
      return const <String>{};
    }
  }

  @override
  Future<void> save(Set<String> keys) async {
    try {
      final file = await _file();
      await file.parent.create(recursive: true);
      final sorted = keys.toList()..sort();
      await file.writeAsString(jsonEncode(sorted));
    } on Object {
      // Unwritable preference storage must not block filtering.
    }
  }
}
