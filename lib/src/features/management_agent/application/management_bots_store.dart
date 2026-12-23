import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/shared/infra/storage/alera_support_directory.dart';
import 'package:path/path.dart' as p;
import 'package:uuid/uuid.dart';

/// A persistent assistant with its own conversations. The first conversation
/// is its Home. Conversations are created for the Bot, never borrowed.
final class ManagementBot {
  const ManagementBot({
    required this.id,
    required this.name,
    required this.purpose,
    this.archived = false,
    this.sessionIds = const [],
    this.worktreesBySession = const {},
    this.avatar,
    this.provider,
    this.pinned = false,
    this.ownSessionIds = const [],
    this.sharesPurpose,
  });

  final String id;
  final String name;
  final String purpose;
  final bool archived;
  final List<String> sessionIds;
  final Map<String, ManagementBotWorktree> worktreesBySession;

  /// A picture ID from the built-in set. An unknown ID uses the default.
  final String? avatar;

  /// The Agent used for new chats. Existing chats keep their own.
  final String? provider;
  final bool pinned;

  /// The conversations created for this Bot. Earlier versions also linked
  /// existing ones without saying so, and those are never archived with it.
  final List<String> ownSessionIds;

  /// Whether the Agent may read [purpose]. Unknown for a Bot saved while it was
  /// still promised to be a local note.
  final bool? sharesPurpose;

  bool get needsPurposeChoice =>
      sharesPurpose == null && purpose.trim().isNotEmpty;

  String get sharedPurpose => sharesPurpose == true ? purpose : '';

  String? get homeSessionId => sessionIds.firstOrNull;

  static final _uuid = RegExp(
    r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
  );
  static bool validId(Object? id) => id is String && _uuid.hasMatch(id);

  ManagementBot copyWith({
    String? name,
    String? purpose,
    bool? archived,
    List<String>? sessionIds,
    Map<String, ManagementBotWorktree>? worktreesBySession,
    String? avatar,
    String? provider,
    bool? pinned,
    List<String>? ownSessionIds,
    bool? sharesPurpose,
  }) => ManagementBot(
    id: id,
    name: name ?? this.name,
    purpose: purpose ?? this.purpose,
    archived: archived ?? this.archived,
    sessionIds: sessionIds ?? this.sessionIds,
    worktreesBySession: worktreesBySession ?? this.worktreesBySession,
    avatar: avatar ?? this.avatar,
    provider: provider ?? this.provider,
    pinned: pinned ?? this.pinned,
    ownSessionIds: ownSessionIds ?? this.ownSessionIds,
    sharesPurpose: sharesPurpose ?? this.sharesPurpose,
  );

  Map<String, Object> toJson() => {
    'id': id,
    'name': name,
    'purpose': purpose,
    'archived': archived,
    'sessionIds': sessionIds,
    if (worktreesBySession.isNotEmpty)
      'worktreesBySession': worktreesBySession.map(
        (id, target) => MapEntry(id, target.toJson()),
      ),
    'avatar': ?avatar,
    'provider': ?provider,
    if (pinned) 'pinned': true,
    if (ownSessionIds.isNotEmpty) 'ownSessionIds': ownSessionIds,
    'sharesPurpose': ?sharesPurpose,
  };

  static ManagementBot fromJson(Object? input) {
    if (input is! Map ||
        !validId(input['id']) ||
        input['name'] is! String ||
        (input['name'] as String).trim().isEmpty ||
        (input['name'] as String).length > 80 ||
        input['purpose'] is! String ||
        (input['purpose'] as String).length > 500 ||
        input['archived'] is! bool ||
        input['sessionIds'] is! List ||
        !(input['sessionIds'] as List).every(validId)) {
      throw const FormatException('Invalid local Bot metadata.');
    }
    String? optional(String key) {
      final value = input[key];
      return value is String && value.isNotEmpty && value.length <= 64
          ? value
          : null;
    }

    final sessionIds = List<String>.unmodifiable(input['sessionIds'] as List);
    final rawTargets = input['worktreesBySession'];
    final targets = <String, ManagementBotWorktree>{};
    if (rawTargets != null) {
      if (rawTargets is! Map || !rawTargets.keys.every(sessionIds.contains)) {
        throw const FormatException(
          'Bot worktree destination has no linked session.',
        );
      }
      for (final entry in rawTargets.entries) {
        targets[entry.key as String] = ManagementBotWorktree.fromJson(
          entry.value,
        );
      }
    }
    return ManagementBot(
      id: input['id'] as String,
      name: input['name'] as String,
      purpose: input['purpose'] as String,
      archived: input['archived'] as bool,
      sessionIds: sessionIds,
      worktreesBySession: Map.unmodifiable(targets),
      avatar: optional('avatar'),
      provider: optional('provider'),
      pinned: input['pinned'] == true,
      ownSessionIds: [
        if (input['ownSessionIds'] case final List own)
          for (final id in sessionIds)
            if (own.contains(id)) id,
      ],
      sharesPurpose: switch (input['sharesPurpose']) {
        final bool value => value,
        _ => null,
      },
    );
  }
}

abstract interface class ManagementBotsRepository {
  Future<List<ManagementBot>> load();
  Future<void> save(List<ManagementBot> bots);
}

final class ManagementBotsStore implements ManagementBotsRepository {
  ManagementBotsStore(this._hostDirectory);

  factory ManagementBotsStore.localHost() => ManagementBotsStore(() async {
    final support = await aleraApplicationSupportDirectory();
    return Directory(p.join(support.path, 'terminal_host'));
  });

  final Future<Directory> Function() _hostDirectory;
  static const _fileName = 'management-bots-v1.json';
  static const _maxBytes = 262144;

  Future<File> _file() async =>
      File(p.join((await _hostDirectory()).path, _fileName));

  static List<ManagementBot> decode(String json) {
    final value = jsonDecode(json);
    if (value is! Map ||
        value['version'] != 1 ||
        value['bots'] is! List ||
        (value['bots'] as List).length > 100) {
      throw const FormatException('Unsupported local Bot metadata.');
    }
    final bots = (value['bots'] as List).map(ManagementBot.fromJson).toList();
    final botIds = <String>{};
    final sessionIds = <String>{};
    for (final bot in bots) {
      if (!botIds.add(bot.id) || !bot.sessionIds.every(sessionIds.add)) {
        throw const FormatException('Duplicate local Bot identity.');
      }
    }
    return List.unmodifiable(bots);
  }

  @override
  Future<List<ManagementBot>> load() async {
    final file = await _file();
    if (!await file.exists()) return const [];
    if (await file.length() > _maxBytes) {
      throw const FormatException('Local Bot metadata is too large.');
    }
    return decode(await file.readAsString());
  }

  @override
  Future<void> save(List<ManagementBot> bots) async {
    final bytes = utf8.encode(
      jsonEncode({
        'version': 1,
        'bots': bots.map((bot) => bot.toJson()).toList(),
      }),
    );
    if (bytes.length > _maxBytes) {
      throw const FormatException('Local Bot metadata is too large.');
    }
    // Validate before replacing an existing profile document.
    decode(utf8.decode(bytes));
    final file = await _file();
    await file.parent.create(recursive: true);
    final temporary = File('${file.path}.${const Uuid().v4()}.tmp');
    try {
      await temporary.writeAsBytes(bytes, flush: true);
      await temporary.rename(file.path);
    } finally {
      if (await temporary.exists()) await temporary.delete();
    }
  }
}
