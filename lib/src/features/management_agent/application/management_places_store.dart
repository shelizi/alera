import 'dart:io';

import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:alera_management/alera_management.dart';
import 'package:path/path.dart' as p;
import 'package:uuid/uuid.dart';

/// Where someone was in each chat, for the next start. It holds no words of a
/// chat.
final class ManagementPlacesFile implements ManagementPlaceStore {
  ManagementPlacesFile(this._directory);

  factory ManagementPlacesFile.localHost() => ManagementPlacesFile(
    () async => Directory(
      p.join((await aleraApplicationSupportDirectory()).path, 'terminal_host'),
    ),
  );

  final Future<Directory> Function() _directory;
  static const _maxBytes = 256 * 1024;

  Future<File> _file() async =>
      File(p.join((await _directory()).path, 'management-places-v1.json'));

  @override
  Future<String?> load() async {
    final file = await _file();
    if (!await file.exists() || await file.length() > _maxBytes) return null;
    return file.readAsString();
  }

  @override
  Future<void> save(String places) async {
    final file = await _file();
    await file.parent.create(recursive: true);
    final temporary = File('${file.path}.${const Uuid().v4()}.tmp');
    try {
      await temporary.writeAsString(places, flush: true);
      await temporary.rename(file.path);
    } finally {
      if (await temporary.exists()) await temporary.delete();
    }
  }
}
