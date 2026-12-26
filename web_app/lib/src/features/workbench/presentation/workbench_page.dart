import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/management/presentation/bots_page.dart';
import 'package:alera_web/src/features/management/presentation/group_chat_page.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/link_opener.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_panes.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/agents_page.dart';
import 'package:alera_web/src/features/workbench/presentation/command_palette.dart';
import 'package:alera_web/src/features/workbench/presentation/host_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/host_settings_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/project_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/resize_handle.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_area.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_rail.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_shortcuts.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_status_bar.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_side_panel.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_sidebar.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The desktop's layout: rail, workspaces, tabs, side panel and status bar. The
/// sides turn into drawers when the window is too narrow for them.
class const WorkbenchPage({
  super.key,
  required final CloudRuntimeProfile initialHost,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkbenchPage> createState() => _WorkbenchPageState();
}

class _WorkbenchPageState extends ConsumerState<WorkbenchPage> {
  static const _sidebarBreakpoint = 800.0;
  static const _panelBreakpoint = 1100.0;

  late CloudRuntimeProfile _host = widget.initialHost;
  final _scaffold = GlobalKey<ScaffoldState>();

  /// The chat the group chat asked for, until Bots are chosen by hand.
  String? _botChat;

  // A new client means a new connection, so every terminal re-attaches.
  (MobileRuntimeClient, String)? _areaOf;
  var _area = GlobalKey<TerminalAreaState>();

  WorkbenchLayoutController get _layout =>
      ref.read(workbenchLayoutControllerProvider.notifier);

  double get _width => MediaQuery.sizeOf(context).width;
  bool get _fixedSidebar => _width >= _sidebarBreakpoint;
  bool get _fixedPanel => _width >= _panelBreakpoint;

  WorkspaceSummary? _workspaceOf(HostCatalog? catalog, String? id) {
    final workspace = catalog?.workspace(id);
    return workspace == null || workspace.isArchived ? null : workspace;
  }

  void _showView(WorkbenchView view) {
    if (view != .bots) _botChat = null;
    ref.read(currentWorkbenchViewProvider.notifier).show(view);
  }

  void _toggleSidebar() => _fixedSidebar
      ? _layout.toggleSidebar()
      : _scaffold.currentState?.openDrawer();

  void _showPanel(WorkbenchPanel panel) {
    _showView(.workspace);
    _layout.showPanel(panel);
    if (!_fixedPanel) _scaffold.currentState?.openEndDrawer();
  }

  void _openHost(CloudRuntimeProfile host) {
    ref.read(workbenchPlaceControllerProvider.notifier).openHost(host.id);
    setState(() => _host = host);
  }

  void _openWorkspace(String workspaceId, {String? tabId}) {
    _showView(.workspace);
    ref
        .read(workbenchPlaceControllerProvider.notifier)
        .openWorkspace(
          workspaceId,
          documents: [
            for (final key in ref.read(documentDraftsProvider).keys)
              if (key.runtimeId == _host.id && key.workspaceId == workspaceId)
                .new(path: key.path),
          ],
        );
    if (tabId != null) {
      ref
          .read(workbenchPanesProvider(_host.id, workspaceId).notifier)
          .open(.terminal(tabId));
    }
  }

  void _openDocument(String workspaceId, WorkbenchDocument document) {
    _showView(.workspace);
    final panes = workbenchPanesProvider(_host.id, workspaceId);
    final item = WorkbenchItem.document(document);
    if (ref.read(panes).showing(item) != null) {
      ref.read(panes.notifier).open(item);
      return;
    }
    final current = ref.read(workbenchPlaceControllerProvider)?.document;
    ref
        .read(workbenchPlaceControllerProvider.notifier)
        .openDocument(
          workspaceId,
          document,
          keepCurrent:
              current != null &&
              (ref.read(panes).showing(.document(current)) != null ||
                  current.isFile &&
                      ref.read(documentDraftsProvider).containsKey((
                        runtimeId: _host.id,
                        workspaceId: workspaceId,
                        path: current.path,
                      ))),
        );
  }

  WorkspaceCommands? get _workspaceCommands {
    final client = ref.read(hostConnectionProvider(_host.id)).value;
    final catalog = ref.read(hostCatalogProvider(_host.id)).value;
    if (client == null || catalog == null) return null;
    return .new(
      context: context,
      ref: ref,
      runtimeId: _host.id,
      client: client,
      catalog: catalog,
      onOpen: _openWorkspace,
      onOpenLink: ref.read(linkOpenerProvider),
    );
  }

  WorkbenchCommands _commands() {
    // A dialog on top has the keyboard to itself.
    if (!(ModalRoute.of(context)?.isCurrent ?? true)) return const {};
    final workspaces = _workspaceCommands;
    final workspace = _workspaceOf(
      workspaces?.catalog,
      ref.read(workbenchPlaceControllerProvider)?.workspaceId,
    );
    final onTabs = ref.read(currentWorkbenchViewProvider) == .workspace;
    final projects = workspaces == null ? null : ProjectCommands(workspaces);
    final project = workspaces?.catalog.projects
        .where((project) => project.id == workspace?.projectId)
        .firstOrNull;
    return {
      .commandPalette: _showPalette,
      .toggleSidebar: _toggleSidebar,
      .openWorkspaceView: () => _showView(.workspace),
      .openAgents: () => _showView(.agents),
      .openGroupChat: () => _showView(.groupChat),
      .openBots: () => _showView(.bots),
      .openSettings: _showSettings,
      if (projects != null && projects.canAdd)
        .addProject: () => unawaited(projects.add()),
      if (workspaces != null &&
          workspaces.canChange &&
          project != null &&
          project.supportsLinkedWorkspaces)
        .newWorkspace: () => unawaited(workspaces.create(project)),
      if (workspace != null) ...{
        .quickOpen: () => _showQuickOpen(workspace.id),
        .togglePanel: _fixedPanel
            ? _layout.togglePanel
            : () => _scaffold.currentState?.openEndDrawer(),
        for (final (panel, command) in const [
          (WorkbenchPanel.explorer, WorkbenchCommand.showExplorer),
          (WorkbenchPanel.search, WorkbenchCommand.findInFiles),
          (WorkbenchPanel.sourceControl, WorkbenchCommand.showSourceControl),
          (WorkbenchPanel.history, WorkbenchCommand.showHistory),
          (WorkbenchPanel.pullRequests, WorkbenchCommand.showPullRequests),
        ])
          if (availablePanels(workspaces?.client).contains(panel))
            command: () => _showPanel(panel),
      },
      if (onTabs) ...?_area.currentState?.commands(),
    };
  }

  void _showSettings() => unawaited(
    showDialog<void>(
      context: context,
      builder: (_) =>
          HostSettingsDialog(runtimeId: _host.id, hostName: _host.name),
    ),
  );

  void _showQuickOpen(String workspaceId) => unawaited(
    showDialog<void>(
      context: context,
      builder: (_) => QuickOpen(
        runtimeId: _host.id,
        workspaceId: workspaceId,
        icon: LucideIcons.file,
        onOpen: (path) => _openDocument(workspaceId, .new(path: path)),
      ),
    ),
  );

  void _showPalette() {
    final catalog = ref.read(hostCatalogProvider(_host.id)).value;
    final commands = _commands();
    unawaited(
      showDialog<void>(
        context: context,
        builder: (_) => CommandPalette(
          entries: [
            for (final command in WorkbenchCommand.values)
              if (commands[command] case final run?
                  when command != WorkbenchCommand.commandPalette)
                .new(
                  title: command.label,
                  icon: LucideIcons.chevronRight,
                  shortcut: command.shortcut(defaultTargetPlatform),
                  onSelected: run,
                ),
            if (catalog != null)
              for (final project in catalog.projects)
                for (final workspace in catalog.workspacesOf(project.id))
                  .new(
                    title: workspace.name,
                    detail: project.name,
                    icon: LucideIcons.layers,
                    onSelected: () => _openWorkspace(workspace.id),
                  ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    // Signing out elsewhere must not leave a workbench on the route stack.
    ref.listen(webAccountControllerProvider, (_, session) {
      if (session == null) {
        Navigator.of(context).popUntil((route) => route.isFirst);
      }
    });
    final connection = ref.watch(hostConnectionProvider(_host.id));
    final place = ref.watch(workbenchPlaceControllerProvider);
    final catalog = ref.watch(hostCatalogProvider(_host.id));
    final view = ref.watch(currentWorkbenchViewProvider);
    final layout = ref.watch(workbenchLayoutControllerProvider);
    final workspace = _workspaceOf(catalog.value, place?.workspaceId);
    if (workspace != null) {
      ref.watch(workspaceFileWatchProvider(_host.id, workspace.id));
    }
    final openLink = ref.watch(linkOpenerProvider);
    final fixedSidebar = _fixedSidebar;
    final fixedPanel = _fixedPanel;
    final widths = layout.fit(_width);
    final sidebar = WorkspaceSidebar(
      runtimeId: _host.id,
      selectedId: workspace?.id,
      selectedTabId: place?.showDocument ?? false ? null : place?.tabId,
      header: HostMenu(host: _host, onSelected: _openHost),
      onOpenLink: openLink,
      onSelected: (selected, {tabId}) {
        _openWorkspace(selected, tabId: tabId);
        _scaffold.currentState?.closeDrawer();
      },
    );
    Widget? panel({VoidCallback? onCollapse}) => workspace == null
        ? null
        : WorkspaceSidePanel(
            key: ValueKey((_host.id, workspace.id)),
            runtimeId: _host.id,
            client: connection.value,
            workspace: workspace,
            panel: layout.panel,
            onPanel: _layout.showPanel,
            onCollapse: onCollapse,
            onOpenLink: openLink,
            onOpen: (document) {
              _openDocument(workspace.id, document);
              _scaffold.currentState?.closeEndDrawer();
            },
          );
    return WorkbenchShortcuts(
      commands: _commands,
      child: WorkbenchShortcutListener(
        child: Scaffold(
          key: _scaffold,
          drawer: fixedSidebar ? null : Drawer(child: SafeArea(child: sidebar)),
          endDrawer: fixedPanel || workspace == null
              ? null
              : Drawer(child: SafeArea(child: panel()!)),
          body: Column(
            children: [
              Expanded(
                child: Row(
                  crossAxisAlignment: .stretch,
                  children: [
                    WorkbenchRail(
                      runtimeId: _host.id,
                      sidebarOpen: fixedSidebar && !layout.sidebarCollapsed,
                      onToggleSidebar: _toggleSidebar,
                      onCommandPalette: _showPalette,
                      onSettings: _showSettings,
                      onHosts: () => Navigator.of(context).pop(),
                    ),
                    if (fixedSidebar && !layout.sidebarCollapsed) ...[
                      SizedBox(width: widths.sidebar, child: sidebar),
                      ResizeHandle(
                        onDrag: (moved) =>
                            _layout.resizeSidebar(widths.sidebar + moved),
                        onDone: _layout.saveWidths,
                      ),
                    ],
                    Expanded(
                      child: _center(connection, catalog, workspace, view),
                    ),
                    if (fixedPanel && workspace != null && view == .workspace)
                      if (layout.panelCollapsed)
                        SidePanelRail(
                          client: connection.value,
                          onExpand: _layout.togglePanel,
                          onPanel: _layout.showPanel,
                        )
                      else ...[
                        ResizeHandle(
                          onDrag: (moved) =>
                              _layout.resizePanel(widths.panel - moved),
                          onDone: _layout.saveWidths,
                        ),
                        SizedBox(
                          width: widths.panel,
                          child: panel(onCollapse: _layout.togglePanel),
                        ),
                      ],
                    if (!fixedPanel && workspace != null)
                      Align(
                        alignment: .topCenter,
                        child: SizedBox(
                          height: AleraWebTokens.headerHeight,
                          child: Center(
                            child: IconAction(
                              tooltip: 'Changes and Files',
                              icon: LucideIcons.panelRight,
                              onPressed: () =>
                                  _scaffold.currentState?.openEndDrawer(),
                            ),
                          ),
                        ),
                      ),
                  ],
                ),
              ),
              WorkbenchStatusBar(
                runtimeId: _host.id,
                hostName: _host.name,
                workspace: workspace,
                onSourceControl: () => _showPanel(.sourceControl),
                onAgents: () => _showView(.agents),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _center(
    AsyncValue<MobileRuntimeClient> connection,
    AsyncValue<HostCatalog> catalog,
    WorkspaceSummary? workspace,
    WorkbenchView view,
  ) {
    if (connection.error case final error? when !connection.isLoading) {
      return AleraEmptyState(
        icon: LucideIcons.unplug,
        message: errorText(error),
        action: FilledButton(
          onPressed: () => ref.invalidate(hostConnectionProvider(_host.id)),
          child: const Text('Reconnect'),
        ),
      );
    }
    final client = connection.value;
    if (client == null || connection.isLoading) {
      return const Center(child: CircularProgressIndicator());
    }
    return Stack(
      fit: .expand,
      children: [
        // Terminals stay attached below the other pages.
        Offstage(
          offstage: view != .workspace,
          child: ExcludeFocus(
            excluding: view != .workspace,
            child: _tabs(client, catalog, workspace, view),
          ),
        ),
        if (view == .agents)
          AgentsPage(runtimeId: _host.id, onOpen: _openWorkspace),
        if (view == .groupChat)
          GroupChatPage(
            key: ValueKey(_host.id),
            runtimeId: _host.id,
            onOpenTerminal: _openWorkspace,
            onOpenChat: (chat) {
              _botChat = chat;
              _showView(.bots);
            },
          ),
        if (view == .bots)
          BotsPage(
            key: ValueKey(_host.id),
            runtimeId: _host.id,
            chatId: _botChat,
          ),
      ],
    );
  }

  Widget _tabs(
    MobileRuntimeClient client,
    AsyncValue<HostCatalog> catalog,
    WorkspaceSummary? workspace,
    WorkbenchView view,
  ) {
    if (workspace == null) {
      return ref.read(workbenchPlaceControllerProvider)?.workspaceId != null &&
              catalog.isLoading
          ? const Center(child: CircularProgressIndicator())
          : const AleraEmptyState(
              icon: LucideIcons.squareTerminal,
              message: 'Select a workspace to open its terminals.',
            );
    }
    if (_areaOf != (client, workspace.id)) {
      _areaOf = (client, workspace.id);
      _area = .new();
    }
    return TerminalArea(
      key: _area,
      client: client,
      runtimeId: _host.id,
      workspaceId: workspace.id,
      onScreen: view == .workspace,
    );
  }
}
