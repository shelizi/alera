import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_status/presentation/agent_identity_icon.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/features/management_agent/application/management_chat_files.dart';
import 'package:alera/src/features/workbench/infra/terminal_clipboard.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// What this desktop offers to a chat.
ManagementChatPlatform managementDesktopChatPlatform(
  WidgetRef ref,
  ManagementAgentClient client, {
  void Function(String sessionId, String title)? openChat,
  VoidCallback? openRoom,
  VoidCallback? onWorkerShown,
  ManagementChatIdentity? identity,
}) => ManagementChatPlatform(
  pickFiles: () async => [
    for (final file in await openFiles()) ManagementAttachment.file(file.path),
  ],
  pastedFiles: () => managementPastedFiles(const NativeTerminalClipboard()),
  findFiles: (sessionId, query) => findManagementChatFiles(
    client: client,
    workbench: ref.read(workbenchControllerProvider),
    files: ref.read(workspaceFileServiceProvider),
    excludedDirectories: ref
        .read(settingsControllerProvider)
        .editor
        .quickOpenExcludedDirectories,
    sessionId: sessionId,
    query: query,
  ),
  openChat: openChat,
  identity: identity,
  agentIcon: managementAgentIcon,
  workChanges: managementWorkChanges(ref.read(runtimeHostClientProvider)),
  roomChanges: managementRoomChanges(ref.read(runtimeHostClientProvider)),
  openRoom: openRoom,
  openWorker: (worker) async {
    final shown = await openManagementWorker(ref, worker);
    if (shown) onWorkerShown?.call();
    return shown;
  },
);

/// Bots whose workers changed, and null once a Host is connected again.
Stream<String?> managementWorkChanges(RuntimeHostClient host) => host
    .runtimeEvents
    .where(
      (event) =>
          event.name == 'botWorkChanged' ||
          event.name == aleraRuntimeHostConnectedEvent,
    )
    .map((event) => event.payload['botId'] as String?);

/// Projects with changed messages in the group chat, and null when any may
/// have changed.
Stream<String?> managementRoomChanges(RuntimeHostClient host) => host
    .runtimeEvents
    .where(
      (event) =>
          event.name == 'roomsChanged' ||
          event.name == aleraRuntimeHostConnectedEvent,
    )
    .map((event) => event.payload['projectId'] as String?);

Future<bool> openManagementWorker(
  WidgetRef ref,
  ManagementAssignment worker,
) async {
  final tab = worker.tabId;
  final choice =
      managementBotWorktreeChoices(ref.read(workbenchControllerProvider))
          .where(
            (choice) =>
                choice.project.id == worker.projectId &&
                choice.workspace.id == worker.workspaceId &&
                choice.workspace.instanceId == worker.workspaceInstanceId,
          )
          .firstOrNull;
  if (tab == null || choice == null) return false;
  final workbench = ref.read(workbenchControllerProvider.notifier);
  final tabs = ref.read(managementBotTabsProvider.notifier);
  await workbench.selectWorkspaceTab(
    workspaceId: choice.workspace.id,
    tabId: tab,
  );
  final shown = ref.read(workbenchControllerProvider).activeTabIdByWorkspace;
  if (shown[choice.workspace.id] != tab) {
    return false;
  }
  tabs.showWorkspace();
  return true;
}

Widget managementAgentIcon(String provider, double size) {
  final type = AgentType.values.where((t) => t.key == provider).firstOrNull;
  return type == null
      ? Icon(Icons.smart_toy_outlined, size: size)
      : AgentIdentityIcon(agentType: type, size: size, showTooltip: false);
}
