import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_icon.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_chat_files.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:flutter/material.dart';

export 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart'
    show
        MobileManagementHostIdentity,
        mobileManagementCapability,
        mobileManagementIdentity;

Future<void> showMobileManagementAgent(
  BuildContext context,
  PairedHostProfile host,
  ManagementSessionMemory memory,
) => showModalBottomSheet<void>(
  context: context,
  isScrollControlled: true,
  useSafeArea: true,
  showDragHandle: true,
  builder: (_) => MobileManagementAgentSheet(host: host, memory: memory),
);

class MobileManagementAgentSheet extends StatefulWidget {
  const MobileManagementAgentSheet({
    super.key,
    required this.host,
    required this.memory,
  });
  final PairedHostProfile host;
  final ManagementSessionMemory memory;
  @override
  State<MobileManagementAgentSheet> createState() =>
      _MobileManagementAgentSheetState();
}

class _MobileManagementAgentSheetState
    extends State<MobileManagementAgentSheet> {
  bool _expanded = false;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
    child: FractionallySizedBox(
      heightFactor: _expanded ? 1 : .72,
      alignment: Alignment.bottomCenter,
      child: MobileManagementGate(
        host: widget.host,
        memory: widget.memory,
        builder: (context, scope) => scope.access != null
            ? ManagementAgentPanel(
                client: scope.client,
                memory: widget.memory,
                mobileAccess: scope.access,
                connected: scope.connected,
                active: scope.active,
                expanded: _expanded,
                platform: ManagementChatPlatform(
                  pickFiles: () => pickMobileChatFiles(context),
                  agentIcon: mobileAgentIcon,
                  roomChanges: scope.roomChanges,
                ),
                onClose: () => Navigator.of(context).pop(),
                onToggleSize: () => setState(() => _expanded = !_expanded),
              )
            : Column(
                children: [
                  ListTile(
                    leading: const Icon(Icons.support_agent),
                    title: const ManagementText('Management Agent'),
                    subtitle: Text(widget.host.effectiveName),
                    trailing: IconButton(
                      tooltip: managementText(context, 'Close'),
                      icon: const Icon(Icons.close),
                      onPressed: () => Navigator.of(context).pop(),
                    ),
                  ),
                  Expanded(child: MobileManagementUnavailable(scope: scope)),
                ],
              ),
      ),
    ),
  );
}
