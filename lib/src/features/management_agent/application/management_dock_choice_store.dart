import 'dart:convert';
import 'dart:io';

import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:alera_management/alera_management.dart';
import 'package:path/path.dart' as p;
import 'package:uuid/uuid.dart';

/// What the small window shows when it opens: the conversation that was chosen
/// in it last, or null for the group chat.
abstract interface class ManagementDockChoiceRepository {
  Future<String?> load();
  Future<void> save(String? sessionId);
}

/// Apart from the tab of the main work area, which has a choice of its own.
final class ManagementDockChoiceStore
    implements ManagementDockChoiceRepository {
  ManagementDockChoiceStore(this._directory);

  factory ManagementDockChoiceStore.localHost() => ManagementDockChoiceStore(
    () async => Directory(
      p.join((await aleraApplicationSupportDirectory()).path, 'terminal_host'),
    ),
  );

  final Future<Directory> Function() _directory;
  static const _maxBytes = 4096;

  Future<File> _file() async =>
      File(p.join((await _directory()).path, 'management-dock-v1.json'));

  @override
  Future<String?> load() async {
    final file = await _file();
    if (!await file.exists()) return null;
    if (await file.length() > _maxBytes) {
      throw const FormatException('The choice is too large.');
    }
    final value = jsonDecode(await file.readAsString());
    if (value is! Map || value['version'] != 1) {
      throw const FormatException('Unsupported choice.');
    }
    final id = value['sessionId'];
    return id is String && ManagementBot.validId(id) ? id : null;
  }

  @override
  Future<void> save(String? sessionId) async {
    final file = await _file();
    await file.parent.create(recursive: true);
    final temporary = File('${file.path}.${const Uuid().v4()}.tmp');
    try {
      await temporary.writeAsString(
        jsonEncode({'version': 1, 'sessionId': sessionId}),
        flush: true,
      );
      await temporary.rename(file.path);
    } finally {
      if (await temporary.exists()) await temporary.delete();
    }
  }
}
