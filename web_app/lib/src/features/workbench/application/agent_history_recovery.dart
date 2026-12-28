import 'package:alera_mobile/remote_client.dart';

/// Goes on with an earlier session of an Agent in a terminal.
class const AgentHistoryRecovery({
  required final MobileRuntimeClient client,
  required final String runtimeId,
  required final MobileHistoryResumeTracker tracker,
}) {
  /// The tab of the session: the one it is still open in, or a new one after
  /// [choose] picked the profile to start it with. Null when nothing was
  /// chosen.
  Future<MobileHistoryLocation?> open(
    MobileHistorySource source, {
    required Future<AgentProfileSummary?> Function(
      List<AgentProfileSummary> profiles,
    )
    choose,
  }) async {
    final access = await client.loadHistoryAccess(source.workspaceId);
    final known = await client.locateAgentHistory(source);
    // An earlier request may have worked although its answer never came.
    final pending = tracker.pending(runtimeId, source);
    if (known.found) {
      if (pending != null) tracker.acknowledge(runtimeId, pending);
      return known;
    }
    if (!access.usable || !access.resumeEnabled) {
      throw StateError('This Host does not let a browser resume sessions.');
    }
    var request = pending;
    if (request == null) {
      final profiles = [
        for (final profile in await client.listAgentProfiles())
          if (profile.agentType == source.provider) profile,
      ];
      if (profiles.isEmpty) {
        throw StateError(
          'Add an Agent profile for this program in the desktop settings first.',
        );
      }
      final profile = await choose(profiles);
      if (profile == null) return null;
      request = tracker.reserve(runtimeId, source, profile.id);
    }
    final started = await client.resumeAgentHistory(request);
    if (!started.found || !started.source.matches(source)) {
      throw StateError('The Host did not confirm the resumed session.');
    }
    tracker.acknowledge(runtimeId, request);
    return started;
  }
}
