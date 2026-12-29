import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_agent_sheet.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_connection.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_worker_route.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Opens the management chat of a Host beside a terminal and counts what waits
/// there. It shows only when the Host offers the chat.
class MobileManagementEntrance extends ConsumerStatefulWidget {
  const MobileManagementEntrance({
    super.key,
    required this.hostId,
    required this.showWorker,
    this.openWorkspace,
    this.bar = false,
    this.onOpenChanged,
  });
  final String hostId;

  /// Draws a line of its own, for a page without one at the bottom.
  final bool bar;

  /// Goes to the tab of an Agent after the chat has closed.
  final ValueChanged<MobileWorkerPlace> showWorker;
  final ValueChanged<bool>? onOpenChanged;

  /// The worktree of the session the chat is opened beside.
  final ValueGetter<WorkspaceSummary?>? openWorkspace;

  @override
  ConsumerState<MobileManagementEntrance> createState() =>
      _MobileManagementEntranceState();
}

class _MobileManagementEntranceState
    extends ConsumerState<MobileManagementEntrance> {
  /// Kept while the connection is replaced, so nothing jumps.
  bool _offered = false;

  @override
  void didUpdateWidget(MobileManagementEntrance old) {
    super.didUpdateWidget(old);
    if (old.hostId != widget.hostId) _offered = false;
  }

  PairedHostProfile? _profile(AsyncValue<List<PairedHostProfile>> hosts) =>
      hosts.value?.where((host) => host.id == widget.hostId).firstOrNull;

  MobileRuntimeClient? _connected(MobileManagementHostIdentity identity) =>
      mounted ? mobileManagementConnection(ref, widget.hostId, identity) : null;

  Future<void> _open(PairedHostProfile host, String? target) async {
    if (ModalRoute.of(context)?.isCurrent != true) return;
    final identity = mobileManagementIdentity(host);
    final memory = ref
        .read(mobileManagementMemoriesProvider)
        .of(host.id, identity)
        .agent;
    if (target != null && _connected(identity) != null) {
      memory
        ..selectedId = target
        ..selectedRoom = null;
    }
    final changed = widget.onOpenChanged;
    changed?.call(true);
    try {
      await showMobileManagementAgent(
        context,
        host,
        memory,
        openWorkspace: widget.openWorkspace?.call(),
        openWorker: (worker) async {
          final client = _connected(identity);
          final place = client == null
              ? null
              : await findMobileWorker(client, worker);
          return place == null ? null : () => widget.showWorker(place);
        },
        openWorktree: (review) async {
          final client = _connected(identity);
          final place = client == null
              ? null
              : await findMobileWorktree(client, review);
          return place == null ? null : () => widget.showWorker(place);
        },
      );
    } finally {
      changed?.call(false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final host = _profile(ref.watch(pairedHostsControllerProvider));
    if (host == null) return _frame(null);
    final identity = mobileManagementIdentity(host);
    final state = ref.watch(hostConnectionControllerProvider(host.id));
    final client = usableMobileManagementClient(state);
    final offers = client?.runtimeCapabilities;
    if (offers != null) _offered = offers.contains(mobileManagementCapability);
    if (!_offered) return _frame(null);
    return _frame(
      ManagementAttentionButton(
        key: ValueKey(('mobile-management-agent', identity)),
        connectionIdentity: state.value,
        active:
            offers != null &&
            offers.contains(mobileManagementAttentionCapability) &&
            ModalRoute.of(context)?.isCurrent == true,
        load: () =>
            mobileManagementAttention(client, () => _connected(identity)),
        onTap: (target) => unawaited(_open(host, target)),
      ),
    );
  }

  Widget _frame(Widget? button) {
    final sized = button == null
        ? const SizedBox.shrink()
        : SizedBox.square(dimension: AleraTokens.minTapTarget, child: button);
    if (!widget.bar) return sized;
    return SafeArea(
      top: false,
      child: button == null
          ? sized
          : ColoredBox(
              color: AleraTokens.surface,
              child: Padding(
                padding: const EdgeInsets.only(
                  right: AleraTokens.terminalInputInset,
                ),
                child: Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: [sized],
                ),
              ),
            ),
    );
  }
}
