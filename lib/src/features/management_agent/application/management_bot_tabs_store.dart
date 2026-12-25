import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:path/path.dart' as p;
import 'package:uuid/uuid.dart';

/// A chat shown in the main work area. The label is only for reading, the
/// conversation is always found by its exact ID.
final class ManagementBotTab {
  const ManagementBotTab(this.sessionId, this.label);

  /// The group chat of a project, which takes part as a tab like any other.
  ManagementBotTab.room(String projectId, String label)
    : this(roomId(projectId), label);

  static const _room = 'room:';
  static const _maxRoomId = 200;
  static String roomId(String projectId) => '$_room$projectId';

  /// Null for a chat.
  static String? projectOf(String id) =>
      id.length > _room.length &&
          id.length <= _maxRoomId &&
          id.startsWith(_room)
      ? id.substring(_room.length)
      : null;

  final String sessionId;
  final String label;
}

typedef ManagementBotTabsRecord = ({
  List<ManagementBotTab> tabs,
  String? activeId,
});

abstract interface class ManagementBotTabsRepository {
  Future<ManagementBotTabsRecord> load();
  Future<void> save(ManagementBotTabsRecord record);
}

/// Kept apart from Workspace tabs: a Bot chat belongs to no Project, so
/// closing or removing a Workspace never touches it.
final class ManagementBotTabsStore implements ManagementBotTabsRepository {
  ManagementBotTabsStore(this._directory);

  factory ManagementBotTabsStore.localHost() => ManagementBotTabsStore(
    () async => Directory(
      p.join((await aleraApplicationSupportDirectory()).path, 'terminal_host'),
    ),
  );

  final Future<Directory> Function() _directory;
  static const _fileName = 'management-bot-tabs-v1.json';
  static const _maxBytes = 65536;
  static const maxTabs = 50;

  Future<File> _file() async =>
      File(p.join((await _directory()).path, _fileName));

  static ManagementBotTabsRecord decode(String json) {
    final value = jsonDecode(json);
    if (value is! Map || value['version'] != 1 || value['tabs'] is! List) {
      throw const FormatException('Unsupported Bot tabs.');
    }
    final seen = <String>{};
    final tabs = [
      for (final row in value['tabs'] as List)
        if (row is Map &&
            row['id'] is String &&
            (ManagementBot.validId(row['id']) ||
                ManagementBotTab.projectOf(row['id'] as String) != null) &&
            seen.add(row['id'] as String))
          ManagementBotTab(row['id'] as String, row['label']?.toString() ?? ''),
    ].take(maxTabs).toList();
    final active = value['activeId'];
    return (
      tabs: tabs,
      activeId: tabs.any((tab) => tab.sessionId == active)
          ? active as String
          : tabs.firstOrNull?.sessionId,
    );
  }

  @override
  Future<ManagementBotTabsRecord> load() async {
    final file = await _file();
    if (!await file.exists()) {
      return (tabs: <ManagementBotTab>[], activeId: null);
    }
    if (await file.length() > _maxBytes) {
      throw const FormatException('Bot tabs are too large.');
    }
    return decode(await file.readAsString());
  }

  @override
  Future<void> save(ManagementBotTabsRecord record) async {
    final file = await _file();
    await file.parent.create(recursive: true);
    final temporary = File('${file.path}.${const Uuid().v4()}.tmp');
    try {
      await temporary.writeAsString(
        jsonEncode({
          'version': 1,
          'activeId': record.activeId,
          'tabs': [
            for (final tab in record.tabs)
              {'id': tab.sessionId, 'label': tab.label},
          ],
        }),
        flush: true,
      );
      await temporary.rename(file.path);
    } finally {
      if (await temporary.exists()) await temporary.delete();
    }
  }
}
