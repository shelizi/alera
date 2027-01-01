import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_type_filter_provider.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_agent_sheet.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_connection.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_offline.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_worker_route.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The group chat as a page of a Host, from edge to edge. Its text, choices
/// and place are those of the sheet beside a terminal.
class MobileManagementPage extends ConsumerStatefulWidget {
  const MobileManagementPage({
    super.key,
    required this.host,
    required this.onAvailable,
    this.groupRequest,
  });
  final PairedHostProfile host;

  /// Told whether this Host has a group chat for this phone, once it is known.
  final ValueChanged<bool> onAvailable;

  /// Another one leads back to the group chat, whatever is shown.
  final Object? groupRequest;

  @override
  ConsumerState<MobileManagementPage> createState() =>
      _MobileManagementPageState();
}

class _MobileManagementPageState extends ConsumerState<MobileManagementPage> {
  bool? _available;

  void _learn(MobileManagementScope scope) {
    final available = scope.access != null
        ? !scope.connected
              ? _available
              : scope.roomChanges != null
        : scope.refused
        ? false
        : _available;
    if (available == _available) return;
    _available = available;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.onAvailable(available!);
    });
  }

  Future<bool> _openWorker(ManagementAssignment worker) async {
    final MobileWorkerPlace? place;
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.host.id).future,
      );
      place = await findMobileWorker(client, worker);
    } on Object {
      return false;
    }
    if (place == null) return false;
    // Something else was opened meanwhile.
    if (!mounted ||
        ModalRoute.of(context)?.isCurrent != true ||
        !TickerMode.valuesOf(context).enabled) {
      return true;
    }
    unawaited(
      Navigator.of(context).push(mobileWorkerRoute(widget.host.id, place)),
    );
    return true;
  }

  Future<bool> _openWorktree(ManagementReview review) async {
    final MobileWorkerPlace? place;
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.host.id).future,
      );
      place = await findMobileWorktree(client, review);
    } on Object {
      return false;
    }
    if (place == null) return false;
    if (!mounted) return true;
    unawaited(
      Navigator.of(context).push(mobileWorkerRoute(widget.host.id, place)),
    );
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final host = widget.host;
    final identity = mobileManagementIdentity(host);
    final memories = ref.watch(mobileManagementMemoriesProvider);
    final memory = memories.of(host.id, identity).agent;
    // Neither another section nor a page above it needs what is new.
    final seen = TickerMode.valuesOf(context).enabled;
    final connection = ref.watch(hostConnectionControllerProvider(host.id));
    final client = usableMobileManagementClient(connection);
    final back = Navigator.of(context).canPop()
        ? BackButton(onPressed: () => Navigator.of(context).maybePop())
        : const SizedBox.shrink();
    return Material(
      color: Theme.of(context).colorScheme.surface,
      child: SafeArea(
        bottom: false,
        child: ManagementAttentionButton.builder(
          key: ValueKey(('mobile-management-page', identity)),
          connectionIdentity: connection.value,
          active:
              seen &&
              ModalRoute.of(context)?.isCurrent != false &&
              client != null &&
              client.runtimeCapabilities.contains(
                mobileManagementAttentionCapability,
              ),
          load: () => mobileManagementAttention(
            client,
            () => mounted
                ? mobileManagementConnection(ref, host.id, identity)
                : null,
          ),
          builder: (context, attention) => ValueListenableBuilder(
            valueListenable: memories.inSheets,
            builder: (context, sheets, _) => sheets.contains(memory)
                ? const SizedBox.shrink()
                : MobileManagementGate(
                    host: host,
                    memory: memory,
                    builder: (context, scope) {
                      _learn(scope);
                      if (scope.access == null) {
                        return Column(
                          children: [
                            Row(
                              children: [
                                back,
                                Expanded(
                                  child: Text(
                                    host.effectiveName,
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: Theme.of(context)
                                        .textTheme
                                        .titleMedium,
                                  ),
                                ),
                              ],
                            ),
                            Expanded(
                              child: MobileManagementOffline(
                                host: host,
                                memory: memory,
                                scope: scope,
                              ),
                            ),
                          ],
                        );
                      }
                      return ManagementAgentPanel(
                        client: scope.client,
                        memory: memory,
                        mobileAccess: scope.access,
                        connected: scope.connected,
                        active: scope.active && seen,
                        page: true,
                        leading: back,
                        attention: attention,
                        groupRequest: widget.groupRequest,
                        platform: mobileManagementChatPlatform(
                          context,
                          scope,
                          openWorker: _openWorker,
                          hostId: host.id,
                          openWorktree: _openWorktree,
                          agentTypeFilter: ref.read(
                            mobileAgentTypeFilterProvider,
                          ),
                        ),
                        onClose: () => Navigator.of(context).maybePop(),
                      );
                    },
                  ),
          ),
        ),
      ),
    );
  }
}
