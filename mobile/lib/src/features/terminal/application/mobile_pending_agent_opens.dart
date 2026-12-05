import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

typedef MobileAgentOpenScope = (String hostId, String workspaceId);

/// One immutable mutation identity, retained across route disposal. It is not
/// persisted to disk and is never shared between paired Hosts or workspaces.
class MobilePendingAgentOpen {
  MobilePendingAgentOpen(this.choice, this.mutationId);

  final MobileAgentTerminalChoice choice;
  final String mutationId;
  bool _running = false;
  bool get running => _running;
}

/// Only one unresolved launch per exact Host/workspace. An abandoned route
/// must not let a second route send another mutation while the first is active.
class MobilePendingAgentOpens {
  final _pending = <MobileAgentOpenScope, MobilePendingAgentOpen>{};

  MobilePendingAgentOpen? pending(MobileAgentOpenScope scope) =>
      _pending[scope];

  bool begin(
    MobileAgentOpenScope scope,
    MobilePendingAgentOpen request, {
    required bool retry,
  }) {
    final current = _pending[scope];
    if (retry ? !identical(current, request) : current != null) return false;
    if (request.running) return false;
    request._running = true;
    _pending[scope] = request;
    return true;
  }

  void finish(
    MobileAgentOpenScope scope,
    MobilePendingAgentOpen request, {
    required bool confirmed,
  }) {
    if (!identical(_pending[scope], request)) return;
    request._running = false;
    if (confirmed) _pending.remove(scope);
  }

  bool discard(MobileAgentOpenScope scope, MobilePendingAgentOpen request) {
    if (!identical(_pending[scope], request) || request.running) return false;
    _pending.remove(scope);
    return true;
  }
}

// Deliberately not autoDispose: returning to a workspace in the same mobile
// app session preserves an uncertain request and its Host receipt identity.
final mobilePendingAgentOpensProvider = Provider<MobilePendingAgentOpens>(
  (ref) => MobilePendingAgentOpens(),
);
