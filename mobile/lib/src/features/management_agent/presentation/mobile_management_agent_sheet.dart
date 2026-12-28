import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_management_file_export.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_clipboard_pictures.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_icon.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_chat_files.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:flutter/material.dart';

export 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart'
    show
        MobileManagementHostIdentity,
        mobileManagementCapability,
        mobileManagementIdentity;

/// Finds the tab of an Agent and returns what goes there, or null when it is
/// gone. The chat closes first.
typedef MobileWorkerOpener = Future<VoidCallback?> Function(
  ManagementAssignment worker,
);

Future<void> showMobileManagementAgent(
  BuildContext context,
  PairedHostProfile host,
  ManagementSessionMemory memory, {
  MobileWorkerOpener? openWorker,
}) => showModalBottomSheet<void>(
  context: context,
  isScrollControlled: true,
  useSafeArea: true,
  builder: (_) => MobileManagementAgentSheet(
    host: host,
    memory: memory,
    openWorker: openWorker,
  ),
);

class MobileManagementAgentSheet extends StatefulWidget {
  const MobileManagementAgentSheet({
    super.key,
    required this.host,
    required this.memory,
    this.openWorker,
  });
  final PairedHostProfile host;
  final ManagementSessionMemory memory;
  final MobileWorkerOpener? openWorker;
  @override
  State<MobileManagementAgentSheet> createState() =>
      _MobileManagementAgentSheetState();
}

class _MobileManagementAgentSheetState
    extends State<MobileManagementAgentSheet> {
  bool _expanded = true;

  Future<bool> _openWorker(ManagementAssignment worker) async {
    final VoidCallback? go;
    try {
      go = await widget.openWorker!(worker);
    } on Object {
      return false;
    }
    if (go == null) return false;
    // It was closed, or something else opened above it meanwhile.
    if (!mounted || ModalRoute.of(context)?.isCurrent != true) return true;
    Navigator.of(context).pop();
    go();
    return true;
  }

  @override
  Widget build(BuildContext context) {
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    return Padding(
      padding: EdgeInsets.only(bottom: keyboard),
      child: FractionallySizedBox(
        // Above a keyboard there is no height left to give away.
        heightFactor: _expanded || keyboard > 0 ? 1 : .72,
        alignment: Alignment.bottomCenter,
        child: Column(
          children: [
            const _DragHandle(),
            Expanded(child: _panel()),
          ],
        ),
      ),
    );
  }

  Widget _panel() => MobileManagementGate(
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
              pastedFiles: supportsMobileClipboardPictures
                  ? pasteMobileClipboardPicture
                  : null,
              hasPastedFiles: supportsMobileClipboardPictures
                  ? hasMobileClipboardPicture
                  : null,
              exportFile: exportManagementFile,
              agentIcon: mobileAgentIcon,
              roomChanges: scope.roomChanges,
              agentChanges: scope.agentChanges,
              openWorker: widget.openWorker == null ? null : _openWorker,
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
  );
}

/// The handle of Material takes 48 pixels, which the messages need more.
class _DragHandle extends StatelessWidget {
  const _DragHandle();

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: AleraTokens.spaceSm),
    child: Container(
      width: 32,
      height: 4,
      decoration: BoxDecoration(
        color: Theme.of(context).colorScheme.outlineVariant,
        borderRadius: BorderRadius.circular(2),
      ),
    ),
  );
}
