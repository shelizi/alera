/// The other computers of the account that this one may ask for work.
class const PeerHostList({
  /// `ok`, or why the server did not list the computers.
  required final String server,
  required final List<PeerHost> hosts,
}) {
  factory PeerHostList.fromJson(Map<String, Object?> json) => PeerHostList(
    server: json['server'] as String? ?? 'serverUnavailable',
    hosts: List<PeerHost>.unmodifiable([
      for (final item in (json['hosts'] as List?) ?? const <Object?>[])
        if (item is Map) PeerHost.fromJson(Map<String, Object?>.from(item)),
    ]),
  );
}

class const PeerHost({
  required final String runtimeId,
  required final String name,
  required final bool online,

  /// `new`, `confirmed`, `keyChanged` or `removed`.
  required final String state,

  /// How many projects and Agents it offered at the last look, null before
  /// one.
  final int? offered,
  final int? offeredAgents,
}) {
  factory PeerHost.fromJson(Map<String, Object?> json) => PeerHost(
    runtimeId: json['runtimeId'] as String? ?? '',
    name: json['name'] as String? ?? '',
    online: json['online'] == true,
    state: json['state'] as String? ?? 'new',
    offered: offeredProjects(json['catalog']),
    offeredAgents: offeredProfiles(json['catalog']),
  );

  static int? offeredProjects(Object? catalog) =>
      catalog is Map ? (catalog['projects'] as List?)?.length ?? 0 : null;

  static int? offeredProfiles(Object? catalog) =>
      catalog is Map ? (catalog['profiles'] as List?)?.length ?? 0 : null;

  /// Whether this computer keeps something about it that can be forgotten.
  bool get isKnown => state != 'new';
}

/// What `peerHosts.refresh` found out about a confirmed computer.
class const PeerHostLook({
  required final String state,
  final int? offered,
  final int? offeredAgents,
}) {
  factory PeerHostLook.fromJson(Map<String, Object?> json) => PeerHostLook(
    state: json['state'] as String? ?? '',
    offered: PeerHost.offeredProjects(json['catalog']),
    offeredAgents: PeerHost.offeredProfiles(json['catalog']),
  );
}

/// The six digits both users compare.
class const PeerPairingAsk({
  required final String name,
  required final String requestId,
  required final String code,
}) {
  factory PeerPairingAsk.fromJson(Map<String, Object?> json) => PeerPairingAsk(
    name: json['name'] as String? ?? '',
    requestId: json['requestId'] as String? ?? '',
    code: json['code'] as String? ?? '',
  );
}

enum PeerHostStanding {
  unpaired,
  checking,
  waiting,
  expired,
  paired,
  needsUpdate,
  notAccepting,
  refused,
  keyChanged,
  removed,
  offline,
  busy,
  unreachable,
}

/// [look] is the newest answer of the computer itself, if it was asked.
PeerHostStanding peerHostStanding(PeerHost host, PeerHostLook? look) {
  switch (host.state) {
    case 'removed':
      return .removed;
    case 'keyChanged':
      return .keyChanged;
    case 'new':
      return host.online ? .unpaired : .offline;
  }
  return switch (look?.state) {
    'allowed' => .paired,
    'waiting' => .waiting,
    'pairingExpired' => .expired,
    'keyChanged' => .keyChanged,
    'offline' => .offline,
    'refusedOrOutdated' ||
    'invalid_request' ||
    'unknown_request' => .needsUpdate,
    'notAccepting' => .notAccepting,
    'revoked' || 'not_approved' => .refused,
    'busy' => .busy,
    null when !host.online => .offline,
    null when host.offered != null => .paired,
    null => .checking,
    _ => .unreachable,
  };
}
