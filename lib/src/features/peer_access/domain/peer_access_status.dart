import 'dart:collection';

/// Bounds enforced by the Runtime Host for peer-access concurrency and quotas.
const int kMinPeerConcurrent = 1;
const int kMaxPeerConcurrent = 8;
const int kMinPeerDailyLimit = 1;
const int kMaxPeerDailyLimit = 1000;

enum PeerSourceState {
  allowed,
  keyChanged,
  revoked;

  static PeerSourceState fromWire(Object? value) {
    return switch (value) {
      'allowed' => PeerSourceState.allowed,
      'keyChanged' => PeerSourceState.keyChanged,
      _ => PeerSourceState.revoked,
    };
  }

  String get wireName => name;
}

/// Optional decision passed when revoking, forgetting, or closing access
/// while remote tasks are still running.
enum PeerActiveWorkDecision {
  stop,
  keep;

  String get wireName => name;
}

class const PeerAccessSettings({
  final bool enabled = false,
  final Set<String> projectIds = const <String>{},

  /// Every project or Agent, also those added later.
  final bool allProjects = false,
  final bool allAgents = false,
  final Map<String, Set<String>> profiles = const <String, Set<String>>{},
  final int maxConcurrent = 2,
  final int dailyLimit = 100,
}) {
  factory fromJson(Map<String, Object?> json) {
    final enabled = json['enabled'];
    final maxConcurrent = json['maxConcurrent'];
    final dailyLimit = json['dailyLimit'];
    if (enabled is! bool || maxConcurrent is! num || dailyLimit is! num) {
      throw const FormatException('Peer access settings payload is malformed.');
    }
    final rawProjects = json['projectIds'];
    final projectIds = rawProjects is List
        ? rawProjects.whereType<String>().toSet()
        : const <String>{};
    final rawProfiles = json['profiles'];
    final profiles = <String, Set<String>>{};
    if (rawProfiles is Map) {
      for (final entry in rawProfiles.entries) {
        final key = entry.key;
        if (key is String) {
          final value = entry.value;
          profiles[key] = value is List
              ? value.whereType<String>().toSet()
              : <String>{};
        }
      }
    }
    return PeerAccessSettings(
      enabled: enabled,
      allProjects: json['allProjects'] == true,
      allAgents: json['allAgents'] == true,
      projectIds: Set<String>.unmodifiable(
        SplayTreeSet<String>.from(projectIds),
      ),
      profiles: Map<String, Set<String>>.unmodifiable(<String, Set<String>>{
        for (final id in SplayTreeSet<String>.from(profiles.keys))
          id: Set<String>.unmodifiable(
            SplayTreeSet<String>.from(profiles[id]!),
          ),
      }),
      maxConcurrent: maxConcurrent.toInt(),
      dailyLimit: dailyLimit.toInt(),
    );
  }

  /// Computers may be paired before anything is offered to them.
  bool get isOpen => enabled;

  bool offersProject(String id) => allProjects || projectIds.contains(id);

  /// Whether the user chose this Agent, confirmed or not.
  bool choosesProfile(String id) => allAgents || profiles.containsKey(id);

  /// As the Host decides it: one that acts without asking needs its own
  /// confirmation, also when all Agents are allowed.
  bool allowsProfile(PeerAccessProfile profile) {
    final agreed = profiles[profile.id];
    return agreed == null
        ? allAgents && !profile.hasRisks
        : profile.risks.every(agreed.contains);
  }

  /// Confirms every risk of [confirmed] at once.
  PeerAccessSettings agreeingTo(Iterable<PeerAccessProfile> confirmed) =>
      copyWith(
        profiles: <String, Set<String>>{
          ...profiles,
          for (final profile in confirmed) profile.id: profile.risks.toSet(),
        },
      );

  PeerAccessSettings copyWith({
    bool? enabled,
    Set<String>? projectIds,
    bool? allProjects,
    bool? allAgents,
    Map<String, Set<String>>? profiles,
    int? maxConcurrent,
    int? dailyLimit,
  }) {
    final nextProjects = projectIds ?? this.projectIds;
    final nextProfiles = profiles ?? this.profiles;
    return PeerAccessSettings(
      enabled: enabled ?? this.enabled,
      allProjects: allProjects ?? this.allProjects,
      allAgents: allAgents ?? this.allAgents,
      projectIds: Set<String>.unmodifiable(
        SplayTreeSet<String>.from(nextProjects),
      ),
      profiles: Map<String, Set<String>>.unmodifiable(<String, Set<String>>{
        for (final id in SplayTreeSet<String>.from(nextProfiles.keys))
          id: Set<String>.unmodifiable(
            SplayTreeSet<String>.from(nextProfiles[id]!),
          ),
      }),
      maxConcurrent: maxConcurrent ?? this.maxConcurrent,
      dailyLimit: dailyLimit ?? this.dailyLimit,
    );
  }

  Map<String, Object?> toJson() {
    return <String, Object?>{
      'enabled': enabled,
      'projectIds': SplayTreeSet<String>.from(projectIds)
          .toList(growable: false),
      'profiles': <String, List<String>>{
        for (final id in SplayTreeSet<String>.from(profiles.keys))
          id: SplayTreeSet<String>.from(profiles[id]!).toList(growable: false),
      },
      'maxConcurrent': maxConcurrent,
      'dailyLimit': dailyLimit,
      // Left out when off, as an older Host knows neither.
      if (allProjects) 'allProjects': true,
      if (allAgents) 'allAgents': true,
    };
  }

  @override
  bool operator ==(Object other) {
    if (identical(this, other)) {
      return true;
    }
    if (other is! PeerAccessSettings ||
        enabled != other.enabled ||
        maxConcurrent != other.maxConcurrent ||
        dailyLimit != other.dailyLimit ||
        allProjects != other.allProjects ||
        allAgents != other.allAgents ||
        projectIds.length != other.projectIds.length ||
        profiles.length != other.profiles.length) {
      return false;
    }
    if (!projectIds.containsAll(other.projectIds)) {
      return false;
    }
    for (final entry in profiles.entries) {
      final otherRisks = other.profiles[entry.key];
      if (otherRisks == null ||
          otherRisks.length != entry.value.length ||
          !otherRisks.containsAll(entry.value)) {
        return false;
      }
    }
    return true;
  }

  @override
  int get hashCode => Object.hash(
    enabled,
    maxConcurrent,
    dailyLimit,
    allProjects,
    allAgents,
    Object.hashAll(SplayTreeSet<String>.from(projectIds)),
    Object.hashAll(
      SplayTreeSet<String>.from(profiles.keys).map(
        (id) => Object.hash(
          id,
          Object.hashAll(SplayTreeSet<String>.from(profiles[id]!)),
        ),
      ),
    ),
  );
}

class const PeerAccessProject({
  required final String id,
  required final String name,
}) {
  factory fromJson(Map<String, Object?> json) {
    final id = json['id'];
    final name = json['name'];
    if (id is! String || name is! String) {
      throw const FormatException('Peer access project payload is malformed.');
    }
    return PeerAccessProject(id: id, name: name);
  }
}

class const PeerAccessProfile({
  required final String id,
  required final String name,
  required final String agentType,
  final List<String> risks = const <String>[],
}) {
  factory fromJson(Map<String, Object?> json) {
    final id = json['id'];
    final name = json['name'];
    final agentType = json['agentType'];
    if (id is! String || name is! String || agentType is! String) {
      throw const FormatException('Peer access profile payload is malformed.');
    }
    final rawRisks = json['risks'];
    final risks = rawRisks is List
        ? SplayTreeSet<String>.from(rawRisks.whereType<String>()).toList()
        : const <String>[];
    return PeerAccessProfile(
      id: id,
      name: name,
      agentType: agentType,
      risks: List<String>.unmodifiable(risks),
    );
  }

  bool get hasRisks => risks.isNotEmpty;
}

class const PeerSource({
  required final String runtimeId,
  required final String name,
  required final String publicKey,
  required final PeerSourceState state,
  final Set<String>? projectIds,
  final Set<String>? profileIds,
  required final DateTime approvedAt,
  final DateTime? lastSeenAt,
}) {
  factory fromJson(Map<String, Object?> json) {
    final runtimeId = json['runtimeId'];
    final name = json['name'];
    final publicKey = json['publicKey'];
    final approvedAtRaw = json['approvedAt'];
    if (runtimeId is! String ||
        name is! String ||
        publicKey is! String ||
        approvedAtRaw is! String) {
      throw const FormatException('Peer source payload is malformed.');
    }
    final approvedAt = DateTime.tryParse(approvedAtRaw);
    if (approvedAt == null) {
      throw const FormatException('Peer source approvedAt is invalid.');
    }
    final lastSeenRaw = json['lastSeenAt'];
    final lastSeenAt = lastSeenRaw is String
        ? DateTime.tryParse(lastSeenRaw)
        : null;
    final rawProjects = json['projectIds'];
    final rawProfiles = json['profileIds'];
    return PeerSource(
      runtimeId: runtimeId,
      name: name,
      publicKey: publicKey,
      state: PeerSourceState.fromWire(json['state']),
      projectIds: rawProjects is List
          ? Set<String>.unmodifiable(
              SplayTreeSet<String>.from(rawProjects.whereType<String>()),
            )
          : null,
      profileIds: rawProfiles is List
          ? Set<String>.unmodifiable(
              SplayTreeSet<String>.from(rawProfiles.whereType<String>()),
            )
          : null,
      approvedAt: approvedAt,
      lastSeenAt: lastSeenAt,
    );
  }
}

class const PeerPairingQuestion({
  required final String runtimeId,
  required final String name,
  required final String requestId,
  required final String code,
  required final DateTime expiresAt,
}) {
  factory fromJson(Map<String, Object?> json) {
    final runtimeId = json['runtimeId'];
    final name = json['name'];
    final requestId = json['requestId'];
    final code = json['code'];
    final expiresAtRaw = json['expiresAt'];
    if (runtimeId is! String ||
        name is! String ||
        requestId is! String ||
        code is! String ||
        expiresAtRaw is! String) {
      throw const FormatException(
        'Peer pairing question payload is malformed.',
      );
    }
    final expiresAt = DateTime.tryParse(expiresAtRaw);
    if (expiresAt == null) {
      throw const FormatException(
        'Peer pairing question expiresAt is invalid.',
      );
    }
    return PeerPairingQuestion(
      runtimeId: runtimeId,
      name: name,
      requestId: requestId,
      code: code,
      expiresAt: expiresAt,
    );
  }
}

class const PeerAuditRecord({
  required final DateTime at,
  required final String runtimeId,
  required final String name,
  required final String action,
  final String? workId,
  required final String outcome,
  final String? reason,
}) {
  factory fromJson(Map<String, Object?> json) {
    final atRaw = json['at'];
    final runtimeId = json['runtimeId'];
    final name = json['name'];
    final action = json['action'];
    final outcome = json['outcome'];
    if (atRaw is! String ||
        runtimeId is! String ||
        name is! String ||
        action is! String ||
        outcome is! String) {
      throw const FormatException('Peer audit record payload is malformed.');
    }
    final at = DateTime.tryParse(atRaw);
    if (at == null) {
      throw const FormatException('Peer audit timestamp is invalid.');
    }
    return PeerAuditRecord(
      at: at,
      runtimeId: runtimeId,
      name: name,
      action: action,
      workId: json['workId'] is String ? json['workId']! as String : null,
      outcome: outcome,
      reason: json['reason'] is String ? json['reason']! as String : null,
    );
  }
}

class const PeerActiveWorkItem({
  required final String assignmentId,
  final String? title,
}) {
  static PeerActiveWorkItem? fromWire(Object? raw) {
    if (raw is! Map) {
      return null;
    }
    final id = raw['assignmentId'];
    if (id is! String || id.isEmpty) {
      return null;
    }
    final title = raw['title'];
    return PeerActiveWorkItem(
      assignmentId: id,
      title: title is String ? title : null,
    );
  }
}

class const PeerAccessStatus({
  required final PeerAccessSettings settings,
  required final bool open,
  required final bool cloudEnabled,
  required final bool signedIn,
  required final Map<String, Object?> relay,
  final List<PeerAccessProject> projects = const <PeerAccessProject>[],
  final List<PeerAccessProfile> profiles = const <PeerAccessProfile>[],
  final List<PeerSource> sources = const <PeerSource>[],
  final PeerPairingQuestion? question,

  /// Null with a Host that cannot rename this computer.
  final String? computerName,
  final String? customName,
  final String? systemName,
}) {
  factory fromJson(Map<String, Object?> json) {
    final rawSettings = json['settings'];
    if (rawSettings is! Map) {
      throw const FormatException('Peer access status payload is malformed.');
    }
    final rawRelay = json['relay'];
    final rawQuestion = json['question'];
    return PeerAccessStatus(
      settings: PeerAccessSettings.fromJson(
        Map<String, Object?>.from(rawSettings),
      ),
      open: json['open'] == true,
      cloudEnabled: json['cloudEnabled'] == true,
      signedIn: json['signedIn'] == true,
      relay: rawRelay is Map
          ? Map<String, Object?>.unmodifiable(
              Map<String, Object?>.from(rawRelay),
            )
          : const <String, Object?>{},
      projects: List<PeerAccessProject>.unmodifiable(
        _decodeList(json['projects'], PeerAccessProject.fromJson),
      ),
      profiles: List<PeerAccessProfile>.unmodifiable(
        _decodeList(json['profiles'], PeerAccessProfile.fromJson),
      ),
      sources: List<PeerSource>.unmodifiable(
        _decodeList(json['sources'], PeerSource.fromJson),
      ),
      question: rawQuestion is Map
          ? PeerPairingQuestion.fromJson(Map<String, Object?>.from(rawQuestion))
          : null,
      computerName: json['computerName'] as String?,
      customName: json['customName'] as String?,
      systemName: json['systemName'] as String?,
    );
  }

  String get relayState {
    final state = relay['state'];
    return state is String ? state : 'disabled';
  }
}

class const PeerAccessMutationResult({
  required final PeerAccessStatus status,
  final List<PeerActiveWorkItem> activeWork = const <PeerActiveWorkItem>[],
  final String? activeWorkAction,
  final List<String> stoppedAssignmentIds = const <String>[],
  final String? activeWorkQuestionId,

  /// Tasks that still waited for files. They end whatever was chosen.
  final int cancelledWaiting = 0,
}) {
  factory fromJson(Map<String, Object?> json) {
    final rawActive = json['activeWork'];
    final activeWork = rawActive is List
        ? rawActive
              .map(PeerActiveWorkItem.fromWire)
              .whereType<PeerActiveWorkItem>()
              .toList(growable: false)
        : const <PeerActiveWorkItem>[];
    final rawStopped = json['stoppedAssignmentIds'];
    final stoppedIds = rawStopped is List
        ? rawStopped.whereType<String>().toList(growable: false)
        : const <String>[];
    final action = json['activeWorkAction'];
    final questionId = json['activeWorkQuestionId'];
    final waiting = json['cancelledWaiting'];
    return PeerAccessMutationResult(
      status: PeerAccessStatus.fromJson(json),
      activeWork: List<PeerActiveWorkItem>.unmodifiable(activeWork),
      activeWorkAction: action is String ? action : null,
      stoppedAssignmentIds: List<String>.unmodifiable(stoppedIds),
      activeWorkQuestionId: questionId is String ? questionId : null,
      cancelledWaiting: waiting is List ? waiting.length : 0,
    );
  }
}

List<T> _decodeList<T>(Object? raw, T Function(Map<String, Object?>) decoder) {
  if (raw is! List) {
    return const <Never>[];
  }
  return raw
      .whereType<Map>()
      .map((item) => decoder(Map<String, Object?>.from(item)))
      .toList(growable: false);
}

/// Returns true when every risk reported by [profile] is recorded in [agreed].
bool isPeerProfileConsentComplete(
  PeerAccessProfile profile,
  Set<String>? agreed,
) {
  if (agreed == null) {
    return false;
  }
  return profile.risks.every(agreed.contains);
}

/// Returns true when moving from [current] to [next] turns access off.
bool isPeerSettingsClosing(
  PeerAccessSettings current,
  PeerAccessSettings next,
) {
  return current.enabled && !next.enabled;
}

/// Human-readable localization key for a risk marker emitted by the Host.
/// Unknown markers fall back to null so callers display the raw marker text.
String? peerRiskDescriptionKey(String marker) {
  if (marker.startsWith('command:')) {
    return 'Uses a custom launch command that Alera cannot inspect.';
  }
  if (marker.startsWith('customExecutable:')) {
    return 'Runs a custom executable chosen in the settings.';
  }
  return switch (marker) {
    'unknownAgent' =>
      'Uses an unknown agent type whose approvals Alera cannot verify.',
    'noKnownApprovals' => 'Does not declare known approval settings.',
    'bypassApprovalsAndSandbox' => 'Bypasses approvals and sandbox checks.',
    'dangerFullAccess' =>
      'Grants full unrestricted filesystem and system access.',
    'neverAsk' => 'Never asks before running actions.',
    'bypassPermissions' => 'Bypasses permission prompts.',
    'dontAsk' => 'Runs actions without asking for confirmation.',
    'allowSkipPermissions' => 'Allows skipping permission prompts.',
    'allowAll' => 'Automatically allows all tool actions.',
    'autopilot' => 'Runs autonomously in autopilot mode.',
    'noAskUser' => 'Proceeds without asking the user.',
    'force' => 'Forces tool execution without approval prompts.',
    'sandboxDisabled' => 'Runs with the sandbox disabled.',
    'trustWorkspace' => 'Automatically trusts the workspace.',
    'skipPermissions' => 'Skips permission checks.',
    'autoApprove' => 'Automatically approves actions.',
    'projectTrust' => 'Automatically approves project trust prompts.',
    'dangerous' => 'Uses dangerous mode without permission prompts.',
    'smart' => 'Uses smart auto-approval mode.',
    'smartApprove' => 'Automatically approves actions classified as safe.',
    'acceptEdits' => 'Changes files without asking.',
    _ => null,
  };
}

String? peerErrorMessageKey(String? code) {
  return switch (code) {
    'peer_settings_changed' =>
      'The settings changed in the meantime. Refresh and try again.',
    'project_not_found' => 'A selected project is no longer available.',
    'profile_not_found' => 'A selected agent profile is no longer available.',
    'profile_risks_not_confirmed' =>
      'Confirm every risk for each selected agent profile before saving.',
    'pairing_expired' =>
      'This pairing request has expired. Start again on the other computer.',
    _ => null,
  };
}
