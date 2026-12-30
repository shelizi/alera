import 'management_session_cache.dart';

/// A local navigation bookmark, not an execution capability or cwd.
final class ManagementBotWorktree {
  const ManagementBotWorktree({
    required this.projectId,
    required this.workspaceId,
    required this.hostId,
    this.instanceId,
  });

  final String projectId;
  final String workspaceId;
  final String hostId;
  final String? instanceId;

  static bool _validKey(Object? value) =>
      value is String && value.isNotEmpty && value.length <= 256;

  factory ManagementBotWorktree.fromJson(Object? input) {
    if (input is! Map ||
        !_validKey(input['projectId']) ||
        !_validKey(input['workspaceId']) ||
        !_validKey(input['hostId']) ||
        (input['instanceId'] != null && !_validKey(input['instanceId']))) {
      throw const FormatException('Invalid Bot worktree destination.');
    }
    return ManagementBotWorktree(
      projectId: input['projectId'] as String,
      workspaceId: input['workspaceId'] as String,
      hostId: input['hostId'] as String,
      instanceId: input['instanceId'] as String?,
    );
  }

  Map<String, Object> toJson() => {
    'projectId': projectId,
    'workspaceId': workspaceId,
    'hostId': hostId,
    'instanceId': ?instanceId,
  };
}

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
    this.model,
    this.effort,
    this.pinned = false,
    this.ownSessionIds = const [],
    this.sharesPurpose,
    this.savedHomeSessionId,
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
  final String? model;
  final String? effort;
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

  /// A Home chosen explicitly. Otherwise the first conversation is Home.
  final String? savedHomeSessionId;
  String? get homeSessionId => sessionIds.contains(savedHomeSessionId)
      ? savedHomeSessionId
      : sessionIds.isEmpty
      ? null
      : sessionIds.first;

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
    String? model,
    String? effort,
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
    model: model ?? this.model,
    effort: effort ?? this.effort,
    pinned: pinned ?? this.pinned,
    ownSessionIds: ownSessionIds ?? this.ownSessionIds,
    sharesPurpose: sharesPurpose ?? this.sharesPurpose,
    savedHomeSessionId: savedHomeSessionId,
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
    'model': ?model,
    'effort': ?effort,
    if (pinned) 'pinned': true,
    if (ownSessionIds.isNotEmpty) 'ownSessionIds': ownSessionIds,
    'sharesPurpose': ?sharesPurpose,
    if (sessionIds.contains(savedHomeSessionId))
      'homeSessionId': ?savedHomeSessionId,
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

    String? longOptional(String key) {
      final value = input[key];
      return value is String && value.isNotEmpty && value.length <= 256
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
      model: longOptional('model'),
      effort: longOptional('effort'),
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
      savedHomeSessionId: optional('homeSessionId'),
    );
  }
}

/// Everything the Host keeps about Bots. [revision] guards the Bots only, so a
/// finished run never makes an open editor stale.
final class ManagementBots {
  const ManagementBots({
    this.revision = 0,
    this.bots = const [],
    this.schedules = const [],
    this.leadId,
    this.changesAnnounced = false,
  });

  factory ManagementBots.fromJson(ManagementJson json) {
    final revision = json['revision'];
    if (revision is! int || json['bots'] is! List) {
      throw const FormatException('Invalid Bots.');
    }
    return ManagementBots(
      revision: revision,
      bots: List.unmodifiable(
        (json['bots']! as List).map(ManagementBot.fromJson),
      ),
      schedules: List.unmodifiable([
        for (final row in managementItems(json['schedules'] ?? const []))
          ManagementBotSchedule.fromJson(row),
      ]),
      leadId: json['leadBotId'] as String?,
      changesAnnounced: json['changesAnnounced'] == true,
    );
  }

  final int revision;
  final List<ManagementBot> bots;
  final List<ManagementBotSchedule> schedules;

  /// The lead of the group chat, which always stays.
  final String? leadId;

  /// Whether the Host tells of every change of these.
  final bool changesAnnounced;
}

enum ManagementBotRunResult { running, needsYou, done, failed, missed }

/// A task the Host gives a Bot at set times. All runs share one chat.
final class ManagementBotSchedule {
  const ManagementBotSchedule({
    required this.id,
    required this.botId,
    required this.name,
    required this.prompt,
    required this.timing,
    this.enabled = true,
    this.sessionId,
    this.nextRunAt,
    this.lastRunAt,
    this.lastResult,
    this.lastError,
    this.deliverToGroupChat = false,
    this.countdownSeconds,
  });

  factory ManagementBotSchedule.fromJson(ManagementJson json) {
    DateTime? time(String key) =>
        json[key] is String ? DateTime.tryParse(json[key]! as String) : null;
    if (!ManagementBot.validId(json['id']) ||
        !ManagementBot.validId(json['botId']) ||
        json['name'] is! String ||
        json['prompt'] is! String) {
      throw const FormatException('Invalid Bot schedule.');
    }
    return ManagementBotSchedule(
      id: json['id']! as String,
      botId: json['botId']! as String,
      name: json['name']! as String,
      prompt: json['prompt']! as String,
      timing: ManagementBotTiming.fromJson(managementJson(json['schedule'])),
      enabled: json['enabled'] == true,
      sessionId: json['sessionId'] as String?,
      nextRunAt: time('nextRunAt'),
      lastRunAt: time('lastRunAt'),
      lastResult: ManagementBotRunResult.values
          .where((result) => result.name == json['lastResult'])
          .firstOrNull,
      lastError: json['lastError'] as String?,
      deliverToGroupChat: json['deliverToGroupChat'] == true,
      countdownSeconds: json['countdownSeconds'] is int
          ? json['countdownSeconds'] as int
          : null,
    );
  }

  final String id;
  final String botId;
  final String name;
  final String prompt;
  final ManagementBotTiming timing;
  final bool enabled;
  final String? sessionId;
  final DateTime? nextRunAt;
  final DateTime? lastRunAt;
  final ManagementBotRunResult? lastResult;
  final String? lastError;
  final bool deliverToGroupChat;
  final int? countdownSeconds;

  ManagementJson toRequest({bool? enabled}) => {
    'id': id,
    'botId': botId,
    'name': name,
    'prompt': prompt,
    'schedule': timing.toJson(),
    'enabled': enabled ?? this.enabled,
    'deliverToGroupChat': deliverToGroupChat,
    if (countdownSeconds != null) 'countdownSeconds': countdownSeconds,
  };
}

enum ManagementBotFrequency {
  hourly,
  daily,
  weekdays,
  weekly,
  once,
  countdown,
  custom,
}

/// When a schedule runs. Anything the simple choices cannot express is kept
/// as its cron text, so opening and saving never changes the meaning.
final class ManagementBotTiming {
  const ManagementBotTiming({
    required this.frequency,
    this.hour = 9,
    this.minute = 0,
    this.weekday = DateTime.monday,
    this.at,
    this.cron = '',
    this.timezone = '',
    this.limits = const {},
  });

  factory ManagementBotTiming.fromJson(ManagementJson json) {
    if (json['oneTime'] is Map) {
      final once = managementJson(json['oneTime']);
      return ManagementBotTiming(
        frequency: ManagementBotFrequency.once,
        at: DateTime.parse(once['at']! as String).toLocal(),
        timezone: once['timezone'] as String? ?? '',
      );
    }
    final recurring = managementJson(json['recurring']);
    final cron = recurring['cron']! as String;
    final timezone = recurring['timezone'] as String? ?? '';
    final limits = {
      for (final entry in recurring.entries)
        if (entry.key != 'cron' &&
            entry.key != 'timezone' &&
            entry.value != null)
          entry.key: entry.value,
    };
    final match = RegExp(
      r'^(\d{1,2}) (\d{1,2}|\*) \* \* (\*|[0-7]|1-5|MON-FRI)$',
    ).firstMatch(cron.trim());
    final hour = match?[2] == '*' ? null : int.tryParse(match?[2] ?? '');
    final days = match?[3];
    final frequency = match == null || (hour == null && days != '*')
        ? ManagementBotFrequency.custom
        : hour == null
        ? ManagementBotFrequency.hourly
        : days == '*'
        ? ManagementBotFrequency.daily
        : days!.length > 1
        ? ManagementBotFrequency.weekdays
        : ManagementBotFrequency.weekly;
    return ManagementBotTiming(
      frequency: frequency,
      hour: hour ?? 9,
      minute: int.tryParse(match?[1] ?? '') ?? 0,
      weekday: frequency == ManagementBotFrequency.weekly
          ? (days == '0' ? DateTime.sunday : int.parse(days!))
          : DateTime.monday,
      cron: cron,
      timezone: timezone,
      limits: limits,
    );
  }

  final ManagementBotFrequency frequency;
  final int hour;
  final int minute;

  /// Monday is 1 and Sunday is 7.
  final int weekday;
  final DateTime? at;
  final String cron;

  /// Empty means the time zone of the computer that runs the Host.
  final String timezone;
  final ManagementJson limits;

  String get expression => switch (frequency) {
    ManagementBotFrequency.hourly => '$minute * * * *',
    ManagementBotFrequency.daily => '$minute $hour * * *',
    ManagementBotFrequency.weekdays => '$minute $hour * * 1-5',
    ManagementBotFrequency.weekly => '$minute $hour * * ${weekday % 7}',
    ManagementBotFrequency.once ||
    ManagementBotFrequency.countdown ||
    ManagementBotFrequency.custom => cron.trim(),
  };

  ManagementJson toJson() =>
      frequency == ManagementBotFrequency.once ||
          frequency == ManagementBotFrequency.countdown
      ? {
          'oneTime': {
            'at': (at ?? DateTime.now()).toUtc().toIso8601String(),
            'timezone': timezone,
          },
        }
      : {
          'recurring': {...limits, 'cron': expression, 'timezone': timezone},
        };
}
