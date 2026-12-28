/// Top-level sections inside a paired host route.
enum MobileHostSection {
  chat,
  workspaces,
  agents,
  quotas;

  static MobileHostSection decode(Object? raw) => switch (raw) {
    'chat' => MobileHostSection.chat,
    'workspaces' => MobileHostSection.workspaces,
    // The tabs had a section of their own before the Agents listed them.
    'agents' || 'tabs' => MobileHostSection.agents,
    'quotas' => MobileHostSection.quotas,
    _ => MobileHostSection.workspaces,
  };
}

/// Persisted snapshot of the last primary mobile destination.
///
/// Only bounded identifiers and the selected host section are stored so cold
/// starts can validate live host and workspace state before rebuilding routes.
class const LastOpenedLocation({
  required final String hostId,
  required final String runtimeId,
  final MobileHostSection section = MobileHostSection.workspaces,
  final String? workspaceId,
  final String? tabId,
}) {
  static const int schemaVersion = 1;
  static const int maxIdentityLength = 512;

  static bool isValidId(String? value) =>
      value != null && value.isNotEmpty && value.length <= maxIdentityLength;

  static LastOpenedLocation? tryFromJson(Object? raw) {
    if (raw is! Map<Object?, Object?>) {
      return null;
    }
    if (raw['version'] != schemaVersion) {
      return null;
    }
    final hostId = raw['hostId'];
    final runtimeId = raw['runtimeId'];
    if (hostId is! String ||
        !isValidId(hostId) ||
        runtimeId is! String ||
        !isValidId(runtimeId)) {
      return null;
    }
    final workspaceId = raw['workspaceId'];
    if (workspaceId != null &&
        (workspaceId is! String || !isValidId(workspaceId))) {
      return null;
    }
    final tabId = raw['tabId'];
    if (tabId != null && (tabId is! String || !isValidId(tabId))) {
      return null;
    }
    final normalizedWorkspaceId = workspaceId as String?;
    return LastOpenedLocation(
      hostId: hostId,
      runtimeId: runtimeId,
      section: MobileHostSection.decode(raw['section']),
      workspaceId: normalizedWorkspaceId,
      tabId: normalizedWorkspaceId == null ? null : tabId as String?,
    );
  }

  Map<String, Object?> toJson() => <String, Object?>{
    'version': schemaVersion,
    'hostId': hostId,
    'runtimeId': runtimeId,
    'section': section.name,
    'workspaceId': ?workspaceId,
    if (workspaceId != null) 'tabId': ?tabId,
  };

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is LastOpenedLocation &&
          hostId == other.hostId &&
          runtimeId == other.runtimeId &&
          section == other.section &&
          workspaceId == other.workspaceId &&
          tabId == other.tabId;

  @override
  int get hashCode =>
      Object.hash(hostId, runtimeId, section, workspaceId, tabId);
}
