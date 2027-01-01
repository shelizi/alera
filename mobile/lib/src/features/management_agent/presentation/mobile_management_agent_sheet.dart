import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_management_file_export.dart';
import 'package:alera_mobile/src/features/management_agent/infra/mobile_clipboard_pictures.dart';
import 'package:alera_mobile/src/core/agent_descriptors.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_type_filter_provider.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_icon.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_chat_files.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_offline.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_review.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

export 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart'
    show
        MobileManagementGate,
        MobileManagementHostIdentity,
        MobileManagementScope,
        MobileManagementUnavailable,
        mobileManagementCapability,
        mobileManagementIdentity;

/// Finds the tab of an Agent and returns what goes there, or null when it is
/// gone. The chat closes first.
typedef MobileWorkerOpener = Future<VoidCallback?> Function(
  ManagementAssignment worker,
);

/// The same for a worktree that was looked at.
typedef MobileWorktreeOpener = Future<VoidCallback?> Function(
  ManagementReview review,
);

Future<void> showMobileManagementAgent(
  BuildContext context,
  PairedHostProfile host,
  ManagementSessionMemory memory, {
  MobileWorkerOpener? openWorker,
  MobileWorktreeOpener? openWorktree,
  WorkspaceSummary? openWorkspace,
}) => showModalBottomSheet<void>(
  context: context,
  isScrollControlled: true,
  useSafeArea: true,
  builder: (_) => MobileManagementAgentSheet(
    host: host,
    memory: memory,
    openWorker: openWorker,
    openWorktree: openWorktree,
    openWorkspace: openWorkspace,
  ),
);

/// What the phone adds to the management chat, on a page as in a sheet.
ManagementChatPlatform mobileManagementChatPlatform(
  BuildContext context,
  MobileManagementScope scope, {
  Future<bool> Function(ManagementAssignment worker)? openWorker,
  required String hostId,
  Future<bool> Function(ManagementReview review)? openWorktree,
  AgentTypeFilterController? agentTypeFilter,
}) => ManagementChatPlatform(
  pickFiles: () => pickMobileChatFiles(context),
  pastedFiles: supportsMobileClipboardPictures
      ? pasteMobileClipboardPicture
      : null,
  hasPastedFiles: supportsMobileClipboardPictures
      ? hasMobileClipboardPicture
      : null,
  exportFile: exportManagementFile,
  agentIcon: mobileAgentIcon,
  canonicalAgentId: canonicalAgentId,
  agentDisplayName: (key) => canonicalAgentDisplayNames[key] ?? key,
  agentTypeFilter: agentTypeFilter,
  roomChanges: scope.roomChanges,
  sessionChanges: scope.sessionChanges,
  agentChanges: scope.agentChanges,
  openWorker: openWorker,
  openReview: (target, view) => unawaited(
    Navigator.of(context).push(
      mobileManagementReviewRoute(
        hostId: hostId,
        client: scope.client,
        target: target,
        view: view,
        openWorktree: openWorktree,
      ),
    ),
  ),
);

class MobileManagementAgentSheet extends ConsumerStatefulWidget {
  const MobileManagementAgentSheet({
    super.key,
    required this.host,
    required this.memory,
    this.openWorker,
    this.openWorktree,
    this.openWorkspace,
  });
  final PairedHostProfile host;
  final ManagementSessionMemory memory;
  final MobileWorkerOpener? openWorker;
  final MobileWorktreeOpener? openWorktree;

  /// The worktree the chat was opened beside.
  final WorkspaceSummary? openWorkspace;
  @override
  ConsumerState<MobileManagementAgentSheet> createState() =>
      _MobileManagementAgentSheetState();
}

class _MobileManagementAgentSheetState
    extends ConsumerState<MobileManagementAgentSheet> {
  bool _expanded = true;
  late final MobileManagementMemories _memories;

  @override
  void initState() {
    super.initState();
    _memories = ref.read(mobileManagementMemoriesProvider);
    // The page below must not be rebuilt while this one is.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _memories.enterSheet(widget.memory);
    });
  }

  @override
  void dispose() {
    final memory = widget.memory;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) => _memories.leaveSheet(memory))
      ..scheduleFrame();
    super.dispose();
  }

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

  /// Closes the page that looked at it and the chat below.
  Future<bool> _openWorktree(ManagementReview review) async {
    final VoidCallback? go;
    try {
      go = await widget.openWorktree!(review);
    } on Object {
      return false;
    }
    if (go == null) return false;
    if (!mounted) return true;
    final sheet = ModalRoute.of(context);
    Navigator.of(context)
      ..popUntil((route) => route == sheet)
      ..pop();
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

  Widget? _openPlace() {
    final opened = widget.openWorkspace;
    if (opened == null) return null;
    final list = ref
        .watch(workspaceListControllerProvider(widget.host.id))
        .value;
    final workspace = list?.workspaceById(opened.id) ?? opened;
    return ManagementOpenPlace(
      project: list?.projects
          .where((project) => project.id == workspace.projectId)
          .firstOrNull
          ?.name,
      worktree: workspace.name,
      branch: workspace.branch,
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
            openPlace: _openPlace(),
            platform: mobileManagementChatPlatform(
              context,
              scope,
              openWorker: widget.openWorker == null ? null : _openWorker,
              hostId: widget.host.id,
              openWorktree: widget.openWorktree == null ? null : _openWorktree,
              agentTypeFilter: ref.read(mobileAgentTypeFilterProvider),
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
              Expanded(
                child: MobileManagementOffline(
                  host: widget.host,
                  memory: widget.memory,
                  scope: scope,
                ),
              ),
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
