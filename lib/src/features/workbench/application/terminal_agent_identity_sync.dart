import 'dart:async';

import 'package:alera/src/features/workbench/application/terminal_agent_identity.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/foundation.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'terminal_agent_identity_sync.g.dart';

const String _coalesceKey = 'terminalAgentIdentities';
final _log = Logger('AleraTerminalAgentIdentity');

/// Display identities by terminal session, separate from the live status that
/// steering and notifications trust.
@Riverpod(keepAlive: true)
class TerminalAgentIdentities extends _$TerminalAgentIdentities {
  @override
  Map<String, TerminalAgentIdentity> build() => const {};

  void replace(Map<String, TerminalAgentIdentity> next) {
    if (!mapEquals(state, next)) state = Map.unmodifiable(next);
  }
}

/// Keeps [TerminalAgentIdentities] current while the sidebar is shown. Listing
/// makes the Host look at its processes, and a changed answer comes back as an
/// `agentPresenceChanged` without `changes`, so nothing here has to poll.
@riverpod
void terminalAgentIdentitySync(Ref ref) {
  final client = ref.watch(runtimeHostClientProvider);
  final coalescer = ref.watch(runtimeChangeCoalescerProvider);
  final identities = ref.watch(terminalAgentIdentitiesProvider.notifier);
  final owner = Object();
  var disposed = false;
  var generation = 0;

  Future<void> refresh() async {
    final requested = ++generation;
    try {
      final next = decodeTerminalAgentIdentities(
        await client.runtimeRequest('orchestration.terminals'),
      );
      if (disposed || requested != generation || next == null) return;
      identities.replace(next);
    } on Object catch (error) {
      // What is known stays until the Host answers again.
      _log.fine('Terminal Agents were not read: ${error.runtimeType}');
    }
  }

  final subscription = client.runtimeEvents.listen((event) {
    if (event.name == 'agentPresenceChanged') {
      if (_mayChangeIdentity(event.payload['changes'])) {
        coalescer.schedule(_coalesceKey, owner, refresh);
      }
    } else if (event.name == aleraRuntimeHostConnectedEvent) {
      coalescer.cancel(_coalesceKey, owner);
      unawaited(refresh());
    }
  });
  ref.onDispose(() {
    disposed = true;
    coalescer.cancel(_coalesceKey, owner);
    unawaited(subscription.cancel());
  });
  unawaited(refresh());
}

/// A changed status already names its Agent. Only its end, or an event that
/// lists no changes, can leave another Agent or none in the terminal.
bool _mayChangeIdentity(Object? changes) =>
    changes is! List ||
    changes.any((change) => change is Map && change['removed'] == true);
