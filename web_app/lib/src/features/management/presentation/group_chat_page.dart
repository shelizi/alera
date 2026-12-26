import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/presentation/management_unavailable.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

Widget managementAgentIcon(String provider, double size) => AgentIdentityIcon(
  agentType: provider,
  size: size,
  showTooltip: false,
  assetPackage: 'alera_mobile',
);

/// The one group chat of the Host, with everyone who works there.
class const GroupChatPage({
  super.key,
  required final String runtimeId,
  required final void Function(String workspaceId, {String? tabId})
  onOpenTerminal,
  required final ValueChanged<String> onOpenChat,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final provider = managementAccessProvider(runtimeId);
    final scope = ref.watch(provider);
    final management = ref.read(provider.notifier);
    if (scope.access == null || !management.supportsRoom && scope.connected) {
      return ManagementUnavailable(
        message: scope.access == null
            ? scope.message
            : 'Update Alera on the computer to use this here.',
        onRefresh: management.check,
      );
    }
    return Material(
      color: AleraTokens.surface,
      child: _GroupChat(
        client: management.client,
        changes: management.roomChanges,
        memory: ref.watch(managementDraftsProvider(runtimeId)).room,
        canControl: scope.connected && scope.access!['canControl'] == true,
        onOpenChat: onOpenChat,
        openWorker: _openWorker,
      ),
    );
  }

  Future<bool> _openWorker(ManagementAssignment worker) async {
    final tabId = worker.tabId;
    if (tabId == null) return false;
    onOpenTerminal(worker.workspaceId, tabId: tabId);
    return true;
  }
}

class const _GroupChat({
  required final ManagementAgentClient client,
  required final Stream<String?> changes,
  required final ManagementSessionMemory memory,
  required final bool canControl,
  required final ValueChanged<String> onOpenChat,
  required final Future<bool> Function(ManagementAssignment worker) openWorker,
}) extends StatefulWidget {
  @override
  State<_GroupChat> createState() => _GroupChatState();
}

class _GroupChatState extends State<_GroupChat> {
  late final _rooms = ManagementRoomsController(widget.client, widget.changes)
    ..open('');

  @override
  void dispose() {
    _rooms.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => ManagementRoomView(
    titled: true,
    controller: _rooms,
    memory: widget.memory,
    canControl: widget.canControl,
    // The Host lets paired devices neither accept results nor stop workers.
    canDecide: false,
    onOpenChat: widget.onOpenChat,
    openWorker: widget.openWorker,
    agentIcon: managementAgentIcon,
  );
}
