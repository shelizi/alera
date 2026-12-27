import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/presentation/management_files.dart';
import 'package:alera_web/src/features/management/presentation/management_unavailable.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

Widget managementAgentIcon(String provider, double size) => AgentIdentityIcon(
  agentType: provider,
  size: size,
  showTooltip: false,
  assetPackage: 'alera_mobile',
);

/// The one group chat of the Host with everyone who works there, beside the
/// other chats to switch to, as on the desktop.
class const GroupChatPage({
  super.key,
  required final String runtimeId,
  required final void Function(String workspaceId, {String? tabId})
  onOpenTerminal,

  /// Chats that are open in a tab of their own.
  final Set<String> elsewhere = const {},
  final ValueChanged<String>? onShowElsewhere,

  /// Leaves the page, for a chat that cannot stay open.
  required final VoidCallback onClose,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<GroupChatPage> createState() => _GroupChatPageState();
}

class _GroupChatPageState extends ConsumerState<GroupChatPage> {
  @override
  void initState() {
    super.initState();
    // The page opens with the group, also after another chat was read here.
    ref.read(managementDraftsProvider(widget.runtimeId)).room.selectedRoom = '';
  }

  @override
  Widget build(BuildContext context) {
    final provider = managementAccessProvider(widget.runtimeId);
    final scope = ref.watch(provider);
    final management = ref.read(provider.notifier);
    final memory = ref.watch(managementDraftsProvider(widget.runtimeId)).room;
    if (scope.access == null || !management.supportsRoom && scope.connected) {
      return ManagementUnavailable(
        message: scope.access == null
            ? scope.message
            : 'Update Alera on the computer to use this here.',
        onRefresh: management.check,
      );
    }
    return ManagementAgentPanel(
      client: management.client,
      memory: memory,
      page: true,
      mobileAccess: scope.access,
      connected: scope.connected,
      onClose: widget.onClose,
      sessionsElsewhere: widget.elsewhere,
      onShowElsewhere: widget.onShowElsewhere,
      platform: ManagementChatPlatform(
        pickFiles: () =>
            pickManagementFiles(ref.read(terminalTransferProvider)),
        roomChanges: management.roomChanges,
        openWorker: _openWorker,
        agentIcon: managementAgentIcon,
      ),
    );
  }

  Future<bool> _openWorker(ManagementAssignment worker) async {
    final tabId = worker.tabId;
    if (tabId == null) return false;
    widget.onOpenTerminal(worker.workspaceId, tabId: tabId);
    return true;
  }
}
