import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_agent_sheet.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_worker_route.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Leads to the management chat of a Host and counts what waits there. Beside
/// a terminal it opens a sheet; the page of a Host has the chat as a section.
class MobileManagementEntrance extends ConsumerStatefulWidget {
  const MobileManagementEntrance({
    super.key,
    required this.hostId,
    required ValueChanged<MobileWorkerPlace> this.showWorker,
    this.bar = false,
    this.onOpenChanged,
  }) : host = null,
       builder = null,
       onSelect = null;

  /// The section of a Host, drawn by [builder] and always there.
  MobileManagementEntrance.section({
    super.key,
    required PairedHostProfile this.host,
    required Widget Function(
      BuildContext context,
      int count,
      VoidCallback onTap,
    )
    this.builder,
    required ValueChanged<String?> this.onSelect,
  }) : hostId = host.id,
       showWorker = null,
       bar = false,
       onOpenChanged = null;
  final String hostId;

  /// Known before the paired Hosts are loaded. Without it the button shows
  /// only when the Host offers the chat.
  final PairedHostProfile? host;
  final Widget Function(BuildContext context, int count, VoidCallback onTap)?
  builder;

  /// Given the conversation in which something waits, if there is one.
  final ValueChanged<String?>? onSelect;

  /// Draws a line of its own, for a page without one at the bottom.
  final bool bar;

  /// Goes to the tab of an Agent after the chat has closed.
  final ValueChanged<MobileWorkerPlace>? showWorker;
  final ValueChanged<bool>? onOpenChanged;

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

  /// Null unless it is the connection of exactly [identity].
  MobileRuntimeClient? _connected(MobileManagementHostIdentity identity) {
    if (!mounted) return null;
    final hosts = ref.read(pairedHostsControllerProvider);
    final current = _profile(hosts);
    if (hosts.hasError ||
        current == null ||
        mobileManagementIdentity(current) != identity) {
      return null;
    }
    return _usable(ref.read(hostConnectionControllerProvider(widget.hostId)));
  }

  static MobileRuntimeClient? _usable(AsyncValue<MobileRuntimeClient> state) {
    final client = state.value;
    return !state.isLoading &&
            !state.hasError &&
            client != null &&
            client.isConnectionUsable
        ? client
        : null;
  }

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
        openWorker: (worker) async {
          final client = _connected(identity);
          final place = client == null
              ? null
              : await findMobileWorker(client, worker);
          return place == null ? null : () => widget.showWorker!(place);
        },
      );
    } finally {
      changed?.call(false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final host =
        _profile(ref.watch(pairedHostsControllerProvider)) ?? widget.host;
    if (host == null) return _frame(null);
    final identity = mobileManagementIdentity(host);
    final state = ref.watch(hostConnectionControllerProvider(host.id));
    final client = _usable(state);
    final offers = client?.runtimeCapabilities;
    if (offers != null) _offered = offers.contains(mobileManagementCapability);
    if (!_offered && widget.host == null) return _frame(null);
    return _frame(
      ManagementAttentionButton(
        key: ValueKey(('mobile-management-agent', identity)),
        connectionIdentity: state.value,
        active:
            offers != null &&
            offers.contains('mobileManagementAttentionV1') &&
            ModalRoute.of(context)?.isCurrent == true,
        load: () async {
          MobileRuntimeClient same() {
            final now = _connected(identity);
            if (now == null || !identical(now, client)) {
              throw StateError('Management Host changed');
            }
            return now;
          }

          final result = await same().request(
            'mobile.management.attention',
            const {},
            const Duration(seconds: 10),
          );
          same();
          return managementJson(result);
        },
        builder: widget.builder,
        onTap: widget.onSelect ?? (target) => unawaited(_open(host, target)),
      ),
    );
  }

  Widget _frame(Widget? button) {
    if (widget.builder != null) return button!;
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
