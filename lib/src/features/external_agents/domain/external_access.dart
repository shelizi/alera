/// What this computer lets external Agents do, as `external.access` says it.
/// Missing and unknown fields are tolerated, and anything unclear reads as the
/// narrower choice.
library;

Map<String, Object?> _map(Object? value) =>
    value is Map ? Map<String, Object?>.from(value) : const <String, Object?>{};

List<Map<String, Object?>> _items(Object? value) => value is List
    ? <Map<String, Object?>>[
        for (final item in value)
          if (item is Map) Map<String, Object?>.from(item),
      ]
    : const <Map<String, Object?>>[];

String _text(Object? value) => value is String ? value : '';

DateTime? _time(Object? value) => DateTime.tryParse(_text(value));

class const ExternalSharedProject({
  required final String projectId,
  final bool allowWrite = false,
  final bool allowCommands = false,

  /// Why the Host does not share it, in its own words.
  final String? blockedReason,
});

class const ExternalAgentRecord({
  required final String agentId,
  required final String displayName,
  final bool canWrite = false,
  final bool allowCommands = false,
  final int maxConcurrent = 1,
  final DateTime? lastSeenAt,
  final bool revoked = false,

  /// The connection it uses now, if it has one.
  final String? grantId,
  final String? clientName,
});

class const ExternalPendingGrant({
  required final String grantId,
  required final String clientName,
  final bool wantsWrite = false,
  final DateTime? firstSeenAt,
});

class const ExternalAccess({
  final bool enabled = false,
  final int revision = 0,
  final String relayState = '',
  final List<ExternalSharedProject> projects = const <ExternalSharedProject>[],
  final List<String> denyGlobs = const <String>[],
  final List<ExternalAgentRecord> agents = const <ExternalAgentRecord>[],
  final List<ExternalPendingGrant> pendingGrants =
      const <ExternalPendingGrant>[],
}) {
  factory ExternalAccess.fromJson(Object? value) {
    final json = _map(value);
    return ExternalAccess(
      enabled: json['enabled'] == true,
      revision: switch (json['revision']) {
        final num revision => revision.toInt(),
        _ => 0,
      },
      relayState: _text(json['relayState']),
      projects: <ExternalSharedProject>[
        for (final item in _items(json['projects']))
          if (_text(item['projectId']).isNotEmpty)
            ExternalSharedProject(
              projectId: _text(item['projectId']),
              allowWrite: item['allowWrite'] == true,
              allowCommands: item['allowCommands'] == true,
              blockedReason: item['blockedReason'] as String?,
            ),
      ],
      denyGlobs: <String>[
        if (json['denyGlobs'] case final List<Object?> globs)
          for (final glob in globs)
            if (glob is String) glob,
      ],
      agents: <ExternalAgentRecord>[
        for (final item in _items(json['agents']))
          if (_text(item['agentId']).isNotEmpty)
            ExternalAgentRecord(
              agentId: _text(item['agentId']),
              displayName: _text(item['displayName']),
              canWrite: item['access'] == 'write',
              allowCommands: item['allowCommands'] == true,
              maxConcurrent: switch (item['maxConcurrent']) {
                final num most => most.toInt().clamp(1, 4),
                _ => 1,
              },
              lastSeenAt: _time(item['lastSeenAt']),
              revoked: item['revoked'] == true,
              grantId: _map(item['grant'])['grantId'] as String?,
              clientName: _map(item['grant'])['clientName'] as String?,
            ),
      ],
      pendingGrants: <ExternalPendingGrant>[
        for (final item in _items(json['pendingGrants']))
          if (_text(item['grantId']).isNotEmpty)
            ExternalPendingGrant(
              grantId: _text(item['grantId']),
              clientName: _text(item['clientName']),
              wantsWrite: item['access'] == 'write',
              firstSeenAt: _time(item['firstSeenAt']),
            ),
      ],
    );
  }

  ExternalSharedProject? project(String id) =>
      projects.where((project) => project.projectId == id).firstOrNull;

  /// Those that can still be given a new connection.
  List<ExternalAgentRecord> get activeAgents =>
      agents.where((agent) => !agent.revoked).toList();
}

/// One call of an external Agent. It never holds contents or arguments.
class const ExternalAuditRecord({
  required final int id,
  final DateTime? at,
  final String agentId = '',
  final String tool = '',
  final String? path,
  final String code = '',
}) {
  static List<ExternalAuditRecord> listFromJson(Object? value) =>
      <ExternalAuditRecord>[
        for (final item in _items(_map(value)['items']))
          if (item['id'] case final num id)
            ExternalAuditRecord(
              id: id.toInt(),
              at: _time(item['at']),
              agentId: _text(item['agentId']),
              tool: _text(item['tool']),
              path: item['path'] as String?,
              code: _text(item['code']),
            ),
      ];
}
