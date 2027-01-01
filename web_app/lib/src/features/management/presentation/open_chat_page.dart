import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/management/application/file_saver.dart';
import 'package:alera_web/src/features/management/application/management_access.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/domain/path_text.dart';
import 'package:alera_web/src/features/management/presentation/bot_commands.dart';
import 'package:alera_web/src/features/management/presentation/chat_drop_area.dart';
import 'package:alera_web/src/features/management/presentation/management_files.dart';
import 'package:alera_web/src/features/management/presentation/management_review_tab.dart';
import 'package:alera_web/src/features/management/presentation/management_unavailable.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/link_opener.dart';
import 'package:alera_web/src/features/workbench/application/web_agent_type_filter_provider.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

Widget _agentIcon(String provider, double size) => AgentIdentityIcon(
  agentType: provider,
  size: size,
  showTooltip: false,
  assetPackage: 'alera_mobile',
);

/// Whether [OpenChatPage] shows a chat, whose first row has room for the buttons
/// of the app, and not a file or a notice.
bool chatHasHeader(WidgetRef ref, String runtimeId) {
  final access = managementAccessProvider(runtimeId);
  return ref.watch(access.select((scope) => scope.access != null)) &&
      switch (ref.watch(shownChatProvider(runtimeId))) {
        null => false,
        OpenChats.roomId => ref.read(access.notifier).supportsRoom,
        _ => true,
      };
}

/// What the pinned chat tab shows: a file, the group chat or the chat of a Bot,
/// the last two with the list of all chats beside them.
class const OpenChatPage({
  super.key,
  required final String runtimeId,

  /// The folder of the workspace whose files are on screen.
  final String? workspacePath,

  /// Where the page behind the chat is.
  final Widget? openPlace,
  required final void Function(String workspaceId, {String? tabId})
  onOpenTerminal,

  /// Opens a file that a message names in its workspace. False, like null,
  /// shows it beside the chat.
  final bool Function(String workspaceId, String path, {int? line})? onOpenFile,

  /// Buttons a phone shows in the first row of the chat, see [chatHasHeader].
  final Widget? leading,
  final Widget? trailing,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tabs = ref.watch(openChatsProvider(runtimeId));
    final provider = managementAccessProvider(runtimeId);
    final scope = ref.watch(provider);
    final management = ref.read(provider.notifier);
    final isRoom = tabs.chat == OpenChats.roomId;
    if (scope.access == null ||
        isRoom && !management.supportsRoom && scope.connected) {
      return ManagementUnavailable(
        message: scope.access == null
            ? scope.message
            : 'Update Alera on the computer to use this here.',
        onRefresh: management.check,
      );
    }
    if (tabs.fileId case final file?) {
      // Every open one keeps its place and zoom.
      return IndexedStack(
        index: tabs.files.indexWhere((open) => open.id == file),
        sizing: .expand,
        children: [for (final open in tabs.files) open.view],
      );
    }
    return ManagementSlowNote(
      slow: scope.connected && scope.isSlow,
      child: ManagementWebLinks(
        onOpen: (address, _) {
          // A message above the chat may stay longer than this page.
          if (context.mounted) ref.read(linkOpenerProvider)(.parse(address));
        },
        child: isRoom
            ? _RoomChat(
                key: ValueKey(runtimeId),
                runtimeId: runtimeId,
                workspacePath: workspacePath,
                onOpenTerminal: onOpenTerminal,
                onOpenFile: onOpenFile,
                openPlace: openPlace,
                leading: leading,
                trailing: trailing,
              )
            : _BotChat(
                key: ValueKey((runtimeId, tabs.chat)),
                runtimeId: runtimeId,
                id: tabs.chat,
                workspacePath: workspacePath,
                onOpenTerminal: onOpenTerminal,
                openPlace: openPlace,
                leading: leading,
                trailing: trailing,
              ),
      ),
    );
  }
}

/// Opens a worktree beside the chat, only to look at.
ManagementReviewOpener _reviewOpener(
  WidgetRef ref,
  String runtimeId,
  ManagementAgentClient client,
  void Function(String workspaceId) openWorkspace,
) =>
    (target, view) => ref
        .read(openChatsProvider(runtimeId).notifier)
        .openFile(
          managementReviewTab(
            runtimeId: runtimeId,
            client: client,
            target: target,
            view: view,
            openWorkspace: openWorkspace,
          ),
        );

class const _RoomChat({
  super.key,
  required final String runtimeId,
  required final String? workspacePath,
  required final Widget? openPlace,
  required final Widget? leading,
  required final Widget? trailing,
  required final void Function(String workspaceId, {String? tabId})
  onOpenTerminal,
  required final bool Function(String workspaceId, String path, {int? line})?
  onOpenFile,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_RoomChat> createState() => _RoomChatState();
}

class _RoomChatState extends ConsumerState<_RoomChat> {
  @override
  void initState() {
    super.initState();
    ref.read(managementDraftsProvider(widget.runtimeId)).room.selectedRoom = '';
  }

  @override
  Widget build(BuildContext context) {
    final provider = managementAccessProvider(widget.runtimeId);
    final scope = ref.watch(provider);
    final management = ref.read(provider.notifier);
    final chats = ref.read(openChatsProvider(widget.runtimeId).notifier);
    final save = ref.watch(fileSaverProvider);
    return ManagementAgentPanel(
      client: management.client,
      memory: ref.watch(managementDraftsProvider(widget.runtimeId)).room,
      page: true,
      mobileAccess: scope.access,
      touch: isTouchDevice,
      openPlace: widget.openPlace,
      leading: widget.leading,
      trailing: widget.trailing,
      connected: scope.connected,
      disconnectedMessage: scope.offlineMessage,
      onClose: chats.leave,
      onChoose: (chat, _) => chats.open(chat ?? OpenChats.roomId),
      composerBuilder: (_, editor, composer) => ChatDropArea(
        editor: editor,
        workspacePath: widget.workspacePath,
        child: composer,
      ),
      platform: ManagementChatPlatform(
        pickFiles: () =>
            pickManagementFiles(ref.read(terminalTransferProvider)),
        roomChanges: management.roomChanges,
        sessionChanges: management.sessionChanges,
        openWorker: _openWorker,
        openReview: _reviewOpener(
          ref,
          widget.runtimeId,
          management.client,
          widget.onOpenTerminal,
        ),
        openLinkedFile: (file, {line}) => switch (file.workspaceId) {
          final workspace? =>
            widget.onOpenFile?.call(workspace, file.shown, line: line) ?? false,
          null => false,
        },
        showFile: chats.openFile,
        exportFile: (name, bytes) async => save(name, bytes),
        exportLabel: 'Download',
        agentIcon: _agentIcon,
        canonicalAgentId: canonicalAgentId,
        agentDisplayName: (key) => canonicalAgentDisplayNames[key] ?? key,
        agentTypeFilter: ref.read(webAgentTypeFilterProvider),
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

class const _BotChat({
  super.key,
  required final String runtimeId,
  required final String id,
  required final String? workspacePath,
  required final void Function(String workspaceId, {String? tabId})
  onOpenTerminal,
  required final Widget? openPlace,
  required final Widget? leading,
  required final Widget? trailing,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_BotChat> createState() => _BotChatState();
}

class _BotChatState extends ConsumerState<_BotChat> {
  /// The files of the worktree the chat works in, listed at the first search
  /// and kept for the next ones.
  ({
    String workspaceId,
    ProviderSubscription<AsyncValue<MobileWorkspaceQuickOpenSession>> files,
  })?
  _index;

  Future<List<ManagementSuggestion>?> _findFiles(
    ManagementBot? bot,
    String query,
  ) async {
    final target = bot?.worktreesBySession[widget.id];
    final workspace = ref
        .read(hostCatalogProvider(widget.runtimeId))
        .value
        ?.workspace(target?.workspaceId);
    // Another computer than the Host cannot be searched.
    if (target == null ||
        target.hostId != 'local' ||
        workspace == null ||
        workspace.projectId != target.projectId) {
      return null;
    }
    final files = workspaceFileIndexProvider(widget.runtimeId, workspace.id);
    if (_index?.workspaceId != workspace.id) {
      _index?.files.close();
      _index = (
        workspaceId: workspace.id,
        files: ref.listenManual(files, (_, _) {}),
      );
    }
    final client = await ref.read(
      hostConnectionProvider(widget.runtimeId).future,
    );
    if (!mounted) return null;
    final index = await ref.read(files.future);
    final found = await client.searchWorkspaceQuickOpen(
      index,
      query,
      limit: 20,
    );
    return [
      for (final match in found)
        (
          insert: pathForPrompt(wholePath(workspace.path, match.relativePath)),
          title: match.relativePath.split('/').last,
          detail: switch (match.relativePath.lastIndexOf('/')) {
            -1 => '',
            final end => match.relativePath.substring(0, end),
          },
        ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final provider = managementAccessProvider(widget.runtimeId);
    final scope = ref.watch(provider);
    final management = ref.read(provider.notifier);
    final chats = ref.read(openChatsProvider(widget.runtimeId).notifier);
    final bots = ref.watch(managementBotsProvider(widget.runtimeId));
    final save = ref.watch(fileSaverProvider);
    final canControl = scope.connected && scope.access?['canControl'] == true;
    final commands = BotCommands(
      context: context,
      ref: ref,
      runtimeId: widget.runtimeId,
      controller: bots,
      canControl: canControl,
    );
    return ListenableBuilder(
      listenable: bots,
      builder: (context, _) {
        final bot = bots.botOf(widget.id);
        return ManagementAgentPanel(
          client: management.client,
          memory: ref.watch(managementDraftsProvider(widget.runtimeId)).bots,
          page: true,
          mobileAccess: scope.access,
          touch: isTouchDevice,
          openPlace: widget.openPlace,
          leading: widget.leading,
          trailing: widget.trailing,
          connected: scope.connected,
          disconnectedMessage: scope.offlineMessage,
          onlySessionId: widget.id,
          onClose: chats.leave,
          onChoose: (chat, _) => chats.open(chat ?? OpenChats.roomId),
          composerBuilder: (_, editor, composer) => ChatDropArea(
            editor: editor,
            workspacePath: widget.workspacePath,
            child: composer,
          ),
          platform: ManagementChatPlatform(
            pickFiles: () =>
                pickManagementFiles(ref.read(terminalTransferProvider)),
            findFiles: (_, query) => _findFiles(bots.botOf(widget.id), query),
            roomChanges: management.roomChanges,
            sessionChanges: management.sessionChanges,
            openReview: _reviewOpener(
              ref,
              widget.runtimeId,
              management.client,
              widget.onOpenTerminal,
            ),
            openChat: (chat, _) => commands.openFork(chat).ignore(),
            removeChat: canControl && bot != null
                ? () => commands.removeChat(bot, widget.id).ignore()
                : null,
            showFile: chats.openFile,
            exportFile: (name, bytes) async => save(name, bytes),
            exportLabel: 'Download',
            agentIcon: _agentIcon,
            identity: bot == null
                ? null
                : ManagementChatIdentity(
                    name: bot.name,
                    purpose: bot.purpose,
                    home: bot.homeSessionId == widget.id,
                    picture: (size) => Icon(
                      managementBotIcons[bot.avatar] ??
                          managementBotIcons['bot'],
                      size: size * 0.7,
                    ),
                  ),
          ),
        );
      },
    );
  }
}
