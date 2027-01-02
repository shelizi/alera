import 'package:alera/src/app/providers.dart';
import 'package:alera/src/features/command_terminal/domain/command_terminal_request.dart';
import 'package:alera/src/features/command_terminal/presentation/command_terminal_launcher.dart';
import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_status/presentation/agent_identity_icon.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_worktree.dart';
import 'package:alera/src/features/management_agent/application/management_chat_files.dart';
import 'package:alera/src/features/management_agent/application/management_editor_context_source.dart';
import 'package:alera/src/features/management_agent/application/management_open_agents.dart';
import 'package:alera/src/features/management_agent/presentation/management_file_views.dart';
import 'package:alera/src/features/management_agent/presentation/management_review_view.dart';
import 'package:alera/src/features/projects/application/project_providers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/agent_profiles/domain/agent_descriptor_registry.dart';
import 'package:alera/src/features/workbench/application/agent_type_filter_provider.dart';
import 'package:alera/src/features/workbench/application/global_agent_dashboard_navigation.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/shared/infra/files/path_identity.dart';
import 'package:alera/src/features/workbench/infra/terminal_clipboard.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// What this desktop offers to a chat.
ManagementChatPlatform managementDesktopChatPlatform(
  WidgetRef ref,
  ManagementAgentClient client, {
  void Function(String sessionId, String title)? openChat,
  VoidCallback? openRoom,
  VoidCallback? onWorkerShown,
  VoidCallback? pairComputers,
  ManagementChatIdentity? identity,
  bool besideEditor = false,
}) => ManagementChatPlatform(
  editorContext: DesktopEditorContextSource(
    attaching: besideEditor,
    state: () => ref.read(workbenchControllerProvider),
    editors: ref.read(editorSessionRegistryProvider),
    openContext: (attached) => openManagementWorkspaceFile(
      ref.read(workbenchControllerProvider.notifier),
      ref.read(workbenchControllerProvider),
      attached.absolutePath,
      line: attached.selectionStart ?? attached.visibleStart,
      editors: ref.read(editorSessionRegistryProvider),
    ),
    // A chat in the work area covers the file that the change is about.
    openForReview: (attached) async {
      ref.read(globalAgentDashboardNavigationProvider.notifier).close();
      ref.read(managementBotTabsProvider.notifier).showWorkspace();
      await openManagementWorkspaceFile(
        ref.read(workbenchControllerProvider.notifier),
        ref.read(workbenchControllerProvider),
        attached.absolutePath,
        editors: ref.read(editorSessionRegistryProvider),
      );
    },
  ),
  pickFiles: () async => [
    for (final file in await openFiles()) ManagementAttachment.file(file.path),
  ],
  pastedFiles: () {
    const clipboard = NativeTerminalClipboard();
    return managementPastedFiles(
      paths: clipboard.readFilePaths,
      text: clipboard.readText,
      savePicture: clipboard.saveImageAsTempFile,
    );
  },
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
  canonicalAgentId: canonicalAgentKey,
  agentDisplayName: (key) => agentDescriptorForKey(key)?.displayName ?? key,
  agentTypeFilter: ref.read(agentTypeFilterProvider).controller,
  workChanges: managementWorkChanges(ref.read(runtimeHostClientProvider)),
  sessionChanges: managementSessionChanges(ref.read(runtimeHostClientProvider)),
  roomChanges: managementRoomChanges(ref.read(runtimeHostClientProvider)),
  agentChanges: managementAgentChanges(ref.read(runtimeHostClientProvider)),
  openRoom: openRoom,
  pairComputers: pairComputers,
  openWorker: (worker) async {
    final shown = await openManagementWorker(ref, worker);
    if (shown) onWorkerShown?.call();
    return shown;
  },
  openWorkspaceFile: (path, {line, stay = false}) async {
    final shown = await openManagementWorkspaceFile(
      ref.read(workbenchControllerProvider.notifier),
      ref.read(workbenchControllerProvider),
      path,
      stay: stay,
      line: line,
      editors: ref.read(editorSessionRegistryProvider),
    );
    if (shown) onWorkerShown?.call();
    return shown;
  },
  showFile: (file) {
    ref.read(globalAgentDashboardNavigationProvider.notifier).close();
    ref.read(managementBotTabsProvider.notifier).openFile(file);
    onWorkerShown?.call();
  },
  openReview: (target, view) {
    ref.read(globalAgentDashboardNavigationProvider.notifier).close();
    ref
        .read(managementBotTabsProvider.notifier)
        .openFile(managementReviewTab(client, target, view));
    onWorkerShown?.call();
  },
  openFile: (path) async =>
      (await ref
              .read(workspaceFolderOpenerProvider)
              .openWithDefaultApplication(path))
          .ok,
  revealFile: (path) async =>
      (await ref.read(workspaceFolderOpenerProvider).reveal(path)).ok,
  viewFile: (path) => managementFileView(path),
  runCommand: (context, title, command) => showCommandTerminalDialog(
    context,
    ref,
    CommandTerminalRequest(title: title, command: command),
  ),
  roomSearchShortcutLabel:
      KeybindingResolver(
            settings: ref.read(settingsControllerProvider).keyboard,
          )
          .effectiveChords(KeyboardActionId.findInRoom)
          .map(
            (chord) => chord.format(isMacOS: KeyboardPlatform.current.isMacOS),
          )
          .join(', '),
);

/// Opens [path] in the worktree it belongs to. False when it belongs to none
/// of this computer, or to another one than the open one while [stay] is set.
Future<bool> openManagementWorkspaceFile(
  WorkbenchController workbench,
  WorkbenchState state,
  String path, {
  bool stay = false,
  int? line,
  EditorSessionRegistry? editors,
}) async {
  final (workspace, relative) =
      managementWorkspaceOf(state, path) ?? (null, '');
  final project = state.projects
      .where((project) => project.id == workspace?.projectId)
      .firstOrNull;
  if (workspace == null || project == null) return false;
  if (state.activeWorkspaceId != workspace.id) {
    if (stay) return false;
    await workbench.selectWorkspace(project: project, workspace: workspace);
  }
  final tab = await workbench.openFileTab(
    workspace: workspace,
    relativePath: relative,
  );
  if (line != null) {
    editors?.reveal(
      tab.id,
      WorkspaceEditorRevealTarget(line: line, column: 1, matchLength: 0),
    );
  }
  return true;
}

/// The innermost worktree around [path] and the place inside of it.
(Workspace, String)? managementWorkspaceOf(WorkbenchState state, String path) {
  (Workspace, String)? found;
  for (final workspace in state.workspacesByProject.values.expand((w) => w)) {
    if (workspace.hostId != 'local') continue;
    if (!isPathWithinOrSame(workspace.path, path) ||
        isSamePath(workspace.path, path)) {
      continue;
    }
    final relative = p.relative(
      withoutWindowsPathPrefix(path),
      from: withoutWindowsPathPrefix(workspace.path),
    );
    if (found == null || relative.length < found.$2.length) {
      found = (workspace, relative);
    }
  }
  return found;
}

/// Bots whose workers changed, and null once a Host is connected again.
Stream<String?> managementWorkChanges(RuntimeHostClient host) => host
    .runtimeEvents
    .where(
      (event) =>
          event.name == 'botWorkChanged' ||
          event.name == aleraRuntimeHostConnectedEvent,
    )
    .map((event) => event.payload['botId'] as String?);

/// One-on-one conversations that changed, and null once a Host is connected
/// again.
Stream<String?> managementSessionChanges(RuntimeHostClient host) => host
    .runtimeEvents
    .where(
      (event) =>
          event.name == 'managementSessionChanged' ||
          event.name == aleraRuntimeHostConnectedEvent,
    )
    .map((event) => event.payload['managementSessionId'] as String?);

/// Conversations of Bots that changed, and null when the Bots did or a Host is
/// connected again.
Stream<String?> managementBotChanges(RuntimeHostClient host) => host
    .runtimeEvents
    .where(
      (event) =>
          event.name == 'managementBotsChanged' ||
          event.name == 'managementSessionChanged' ||
          event.name == aleraRuntimeHostConnectedEvent,
    )
    .map((event) => event.payload['managementSessionId'] as String?);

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
                // The Agent of a question card names no instance.
                (worker.workspaceInstanceId.isEmpty ||
                    choice.workspace.instanceId == worker.workspaceInstanceId),
          )
          .firstOrNull;
  if (tab == null || choice == null) return false;
  final workbench = ref.read(workbenchControllerProvider.notifier);
  final tabs = ref.read(managementBotTabsProvider.notifier);
  // Showing the tab takes the chat away, and `ref` with it.
  final container = ProviderScope.containerOf(ref.context, listen: false);
  await workbench.selectWorkspaceTab(
    workspaceId: choice.workspace.id,
    tabId: tab,
  );
  final shown = container
      .read(workbenchControllerProvider)
      .activeTabIdByWorkspace;
  if (shown[choice.workspace.id] != tab) {
    return false;
  }
  tabs.showWorkspace();
  return true;
}

Widget managementAgentIcon(String provider, double size) {
  final canonical = canonicalAgentKey(provider);
  final type = AgentType.values.where((t) => t.key == canonical).firstOrNull;
  return type == null
      ? Icon(Icons.smart_toy_outlined, size: size)
      : AgentIdentityIcon(agentType: type, size: size, showTooltip: false);
}
