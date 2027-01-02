import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/version/application/web_update.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/automations/presentation/automations_page.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/application/room_status.dart';
import 'package:alera_web/src/features/management/presentation/chat_tabs.dart';
import 'package:alera_web/src/features/management/presentation/open_chat_page.dart';
import 'package:alera_web/src/features/quotas/presentation/quotas_page.dart';
import 'package:alera_web/src/features/workbench/domain/web_host_retry_policy.dart';
import 'package:alera_web/src/features/workbench/application/agent_alerts.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/kept_terminals.dart';
import 'package:alera_web/src/features/workbench/application/link_opener.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_session.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_panes.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/agent_history_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/agents_page.dart';
import 'package:alera_web/src/features/workbench/presentation/archived_workspaces_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/collapsed_projects.dart';
import 'package:alera_web/src/features/workbench/presentation/command_palette.dart';
import 'package:alera_web/src/features/workbench/presentation/host_details_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/host_settings_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/phone_workbench.dart';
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

  // A new client means a new connection, so every terminal re-attaches.
  (MobileRuntimeClient, String)? _areaOf;
  var _area = GlobalKey<TerminalAreaState>();
  KeptTerminals? _kept;

  WorkbenchLayoutController get _layout =>
      ref.read(workbenchLayoutControllerProvider.notifier);

  double get _width => MediaQuery.sizeOf(context).width;
  bool get _phone => isPhoneSized(MediaQuery.sizeOf(context));
  bool get _fixedSidebar => !_phone && _width >= _sidebarBreakpoint;
  bool get _fixedPanel => !_phone && _width >= _panelBreakpoint;

  WorkspaceSummary? _workspaceOf(HostCatalog? catalog, String? id) {
    final workspace = catalog?.workspace(id);
    return workspace == null || workspace.isArchived ? null : workspace;
  }

  void _showView(WorkbenchView view) =>
      ref.read(currentWorkbenchViewProvider.notifier).show(view);

  /// The page a phone goes back to, and what the browser's way back takes
  /// before it leaves this Host. A drawer that opens later goes first.
  ({WorkbenchView view, LocalHistoryEntry entry})? _wayBack;

  /// The page about to be shown because the user went to it, which is no step
  /// to take back.
  WorkbenchView? _chosen;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (!_phone) _forgetWayBack();
  }

  @override
  void dispose() {
    _kept?.dispose();
    super.dispose();
  }

  void _forgetWayBack() {
    final way = _wayBack;
    // Removing it must not go there.
    _wayBack = null;
    way?.entry.remove();
  }

  void _viewChanged(WorkbenchView? before, WorkbenchView view) {
    final chosen = _chosen == view;
    _chosen = null;
    _forgetWayBack();
    if (chosen || before == null || before == view || !_phone) return;
    final entry = LocalHistoryEntry(
      onRemove: () {
        if (_wayBack == null || !mounted) return;
        _wayBack = null;
        _chosen = before;
        _showView(before);
      },
    );
    _wayBack = (view: before, entry: entry);
    ModalRoute.of(context)?.addLocalHistoryEntry(entry);
  }

  void _choose(WorkbenchView view) {
    if (view == ref.read(currentWorkbenchViewProvider)) {
      setState(_forgetWayBack);
    } else {
      _chosen = view;
    }
    if (view == .chats) {
      // Back to the chat that was open last, or to the group chat.
      ref.read(openChatsProvider(_host.id).notifier).showChat();
    } else {
      _showView(view);
    }
  }

  void _toggleSidebar() => _fixedSidebar
      ? _layout.toggleSidebar()
      : _scaffold.currentState?.openDrawer();

  void _showPanel(WorkbenchPanel panel) {
    _showView(.workspace);
    _layout.showPanel(panel);
    if (!_fixedPanel) _scaffold.currentState?.openEndDrawer();
  }

  /// Shows it above the page a phone is on, which stays behind the drawer.
  void _openPanelDrawer(WorkbenchPanel panel) {
    _layout.showPanel(panel);
    _scaffold.currentState?.openEndDrawer();
  }

  void _openHost(CloudRuntimeProfile host) {
    ref.read(workbenchPlaceControllerProvider.notifier).openHost(host.id);
    setState(() {
      _forgetWayBack();
      _host = host;
    });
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
    final place = ref.read(workbenchPlaceControllerProvider);
    if (place?.documents.contains(document) ?? false) {
      ref.read(panes.notifier).open(.document(document));
      // Goes to its line.
      if (document.line != null) {
        ref
            .read(workbenchPlaceControllerProvider.notifier)
            .openDocument(workspaceId, document);
      }
      return;
    }
    final layout = ref.read(panes);
    final current = place?.documents
        .where((open) => open == place.document)
        .firstOrNull;
    ref
        .read(workbenchPlaceControllerProvider.notifier)
        .openDocument(
          workspaceId,
          document,
          keepCurrent:
              current != null &&
              (current.kept ||
                  layout.paneOf(.document(current)) != layout.focused ||
                  current.isFile &&
                      ref.read(documentDraftsProvider).containsKey((
                        runtimeId: _host.id,
                        workspaceId: workspaceId,
                        path: current.path,
                      ))),
        );
  }

  /// Files the workspace cannot show. The chat offers to download them.
  static final _onlyToDownload = RegExp(
    r'\.(apk|aab|ipa|exe|msi|dmg|deb|rpm|zip|7z|rar|gz|tgz|xz|zst|tar|jar|'
    r'docx?|xlsx?|pptx?|mp[34]|mov|webm|wav)$',
    caseSensitive: false,
  );

  /// Opens a file that a message names. The way back leads to the chat.
  bool _openChatFile(String workspaceId, String path, {int? line}) {
    final catalog = ref.read(hostCatalogProvider(_host.id)).value;
    if (_workspaceOf(catalog, workspaceId) == null ||
        _onlyToDownload.hasMatch(path)) {
      return false;
    }
    _openWorkspace(workspaceId);
    _openDocument(workspaceId, .new(path: path, line: line));
    return true;
  }

  /// Null when there is no earlier or later workspace.
  VoidCallback? _step(HostCatalog? catalog, int by) {
    final navigation = workspaceNavigationProvider(_host.id);
    final next = ref
        .read(navigation)
        .move(by, (id) => _workspaceOf(catalog, id) != null);
    return next == null
        ? null
        : () => _openWorkspace(ref.read(navigation.notifier).goTo(next));
  }

  void _searchHistory(MobileRuntimeClient client) => unawaited(
    showDialog<void>(
      context: context,
      builder: (_) => AgentHistoryDialog(
        runtimeId: _host.id,
        client: client,
        catalog: ref.read(hostCatalogProvider(_host.id)).value,
        onOpen: _openWorkspace,
      ),
    ),
  );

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
      .goBack: ?_step(workspaces?.catalog, -1),
      .goForward: ?_step(workspaces?.catalog, 1),
      if (workspaces?.client case final client?
          when client.supportsAgentHistory)
        .searchAgentHistory: () => _searchHistory(client),
      .openGroupChat: ref.read(openChatsProvider(_host.id).notifier).toggleRoom,
      .openHosts: _showHosts,
      .openAutomations: () => _showView(.automations),
      .openSettings: _showSettings,
      // There without a workspace too, to say why nothing can be searched.
      .quickOpen: _showQuickOpen,
      if (projects != null && projects.canAdd)
        .addProject: () => unawaited(projects.add()),
      if (workspaces != null &&
          workspaces.canChange &&
          project != null &&
          project.supportsLinkedWorkspaces)
        .newWorkspace: () => unawaited(workspaces.create(project)),
      if (workspace != null) ...{
        .togglePanel: _fixedPanel
            ? _layout.togglePanel
            : () => _scaffold.currentState?.openEndDrawer(),
        for (final (panel, command) in const [
          (WorkbenchPanel.explorer, WorkbenchCommand.showExplorer),
          (WorkbenchPanel.search, WorkbenchCommand.findInFiles),
          (WorkbenchPanel.sourceControl, WorkbenchCommand.showSourceControl),
          (WorkbenchPanel.pullRequests, WorkbenchCommand.showPullRequests),
        ])
          if (availablePanels(workspaces?.client).contains(panel))
            command: () => _showPanel(panel),
        if (workspaces!.client.supportsWorkspaceGitHistory)
          .showHistory: () {
            _layout.showCommits(open: true);
            _showPanel(.sourceControl);
          },
      },
      if (onTabs) ...?_area.currentState?.commands(),
    };
  }

  void _showHosts() {
    _forgetWayBack();
    Navigator.of(context).pop();
  }

  void _showSettings() => unawaited(
    showDialog<void>(
      context: context,
      builder: (_) =>
          HostSettingsDialog(runtimeId: _host.id, hostName: _host.name),
    ),
  );

  Future<void> _showArchived() async {
    final catalog = ref.read(hostCatalogProvider(_host.id)).value;
    if (catalog == null) return;
    final chosen = await showDialog<WorkspaceSummary>(
      context: context,
      builder: (_) => ArchivedWorkspacesDialog(catalog: catalog),
    );
    if (chosen != null && mounted) await _workspaceCommands?.restore(chosen);
  }

  void _showHostDetails() => unawaited(
    showDialog<void>(
      context: context,
      builder: (_) => HostDetailsDialog(host: _host),
    ),
  );

  /// This Host among the devices of the account. Null with an older server,
  /// which cannot rename it either.
  CloudDevice? _hostDevice() => ref
      .read(accountDevicesProvider)
      .value
      ?.where((device) => device.isHost && device.id == _host.id)
      .firstOrNull;

  /// Renames it for the whole account, as the list of devices does.
  Future<void> _renameHost(CloudDevice device) async {
    final name = await askName(
      context,
      title: 'Rename Host',
      message: 'This changes the name shown on all devices of this account.',
      current: device.name,
      // Matches the limit in `cloud/src/relay/devices.rs`.
      maxLength: 64,
    );
    if (name == null || !mounted) return;
    try {
      await ref
          .read(webAccountControllerProvider)
          ?.changeDevice(device, .rename, value: name);
    } on Object catch (error) {
      if (mounted) showError(context, error);
      return;
    }
    if (!mounted) return;
    ref
      ..invalidate(accountDevicesProvider)
      ..invalidate(onlineHostsProvider);
    if (_host.id != device.id) return;
    setState(
      () => _host = .new(
        id: _host.id,
        name: name,
        lastSeenAt: _host.lastSeenAt,
        relayPublicKey: _host.relayPublicKey,
        relayKeyVersion: _host.relayKeyVersion,
      ),
    );
  }

  void _showQuickOpen() => unawaited(
    showDialog<void>(
      context: context,
      builder: (_) => Consumer(
        builder: (_, ref, _) {
          final catalog = ref.watch(hostCatalogProvider(_host.id)).value;
          final workspaceId = _workspaceOf(
            catalog,
            ref.watch(workbenchPlaceControllerProvider)?.workspaceId,
          )?.id;
          return QuickOpen(
            // Nothing found in one workspace is kept for another.
            key: ValueKey(workspaceId),
            runtimeId: _host.id,
            workspaceId: workspaceId,
            icon: LucideIcons.file,
            folders: {
              for (final workspace
                  in catalog?.workspaces ?? const <WorkspaceSummary>[])
                if (!workspace.isArchived) workspace.id: workspace.path,
            },
            onOpen: (workspaceId, document) {
              _openWorkspace(workspaceId);
              _openDocument(workspaceId, document);
            },
          );
        },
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
                  title: context.tr(command.label),
                  // A command keeps its English name in every language.
                  keywords: command.label,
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
    // A Host is often back because everything was updated.
    ref.listen(hostConnectionProvider(_host.id), (previous, next) {
      if (previous?.hasError == true && !next.isLoading && !next.hasError) {
        unawaited(ref.read(webUpdateProvider.notifier).check());
      }
    });
    final place = ref.watch(workbenchPlaceControllerProvider);
    final catalog = ref.watch(hostCatalogProvider(_host.id));
    final view = ref.watch(currentWorkbenchViewProvider);
    ref.listen(currentWorkbenchViewProvider, _viewChanged);
    final layout = ref.watch(workbenchLayoutControllerProvider);
    final workspace = _workspaceOf(catalog.value, place?.workspaceId);
    if (workspace != null) {
      ref.watch(workspaceFileWatchProvider(_host.id, workspace.id));
    }
    // Kept here because the sidebar may be hidden while workspaces change.
    ref.listen(workspaceNavigationProvider(_host.id), (_, _) {});
    ref.listen(roomAlertsProvider(_host.id), (_, _) {});
    ref.listen(agentAlertsProvider(_host.id), (_, clicked) {
      if (clicked != null) {
        _openWorkspace(clicked.workspaceId, tabId: clicked.tabId);
      }
    });
    // Read before the menu opens, which cannot wait for it.
    if (_phone) ref.watch(accountDevicesProvider);
    final openLink = ref.watch(linkOpenerProvider);
    final fixedSidebar = _fixedSidebar;
    final fixedPanel = _fixedPanel;
    final widths = layout.fit(_width);
    final sidebar = WorkspaceSidebar(
      runtimeId: _host.id,
      selectedId: workspace?.id,
      selectedTabId: place?.showDocument ?? false ? null : place?.tabId,
      onChatOpened: () => _scaffold.currentState?.closeDrawer(),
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
    Widget drawer(Widget child) => _phone
        ? PhoneDrawer(child: child)
        : Drawer(child: SafeArea(child: child));
    return WorkbenchShortcuts(
      commands: _commands,
      child: WorkbenchShortcutListener(
        child: Scaffold(
          key: _scaffold,
          drawer: fixedSidebar
              ? null
              : drawer(_phone ? _withStatus(sidebar, workspace) : sidebar),
          endDrawer: fixedPanel || workspace == null ? null : drawer(panel()!),
          body: _phone
              ? _phoneBody(connection, catalog, workspace, view)
              : Column(
                  children: [
                    Expanded(
                      child: Row(
                        crossAxisAlignment: .stretch,
                        children: [
                          WorkbenchRail(
                            runtimeId: _host.id,
                            sidebarOpen:
                                fixedSidebar && !layout.sidebarCollapsed,
                            onToggleSidebar: _toggleSidebar,
                            onQuickOpen: _showQuickOpen,
                            onCommandPalette: _showPalette,
                            onSettings: _showSettings,
                            projects: fixedSidebar && !layout.sidebarCollapsed
                                ? null
                                : _collapsedProjects(workspace),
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
                            child: _center(
                              connection,
                              catalog,
                              workspace,
                              view,
                            ),
                          ),
                          if (fixedPanel &&
                              workspace != null &&
                              (view == .workspace || view == .chats))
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
                      host: _host,
                      onHostSelected: _openHost,
                      onManageHosts: _showHosts,
                      workspace: workspace,
                      onOpenWorkspace: _openWorkspace,
                      onOpenCommitGraph: (workspaceId) =>
                          _openDocument(workspaceId, .commitGraph),
                    ),
                  ],
                ),
        ),
      ),
    );
  }

  Widget _withStatus(Widget sidebar, WorkspaceSummary? workspace) => Column(
    children: [
      Expanded(child: sidebar),
      PhoneStatus(
        host: _host,
        onHostSelected: (host) {
          _scaffold.currentState?.closeDrawer();
          _openHost(host);
        },
        onManageHosts: () {
          _scaffold.currentState?.closeDrawer();
          _showHosts();
        },
        workspace: workspace,
        onOpenWorkspace: (id) {
          _openWorkspace(id);
          _scaffold.currentState?.closeDrawer();
        },
      ),
    ],
  );

  /// One thing at a time: the projects and the files are drawers, and the pages
  /// of the rail are along the bottom.
  Widget _phoneBody(
    AsyncValue<MobileRuntimeClient> connection,
    AsyncValue<HostCatalog> catalog,
    WorkspaceSummary? workspace,
    WorkbenchView view,
  ) {
    final project = catalog.value?.projects
        .where((project) => project.id == workspace?.projectId)
        .firstOrNull;
    final onTabs = view == .workspace && workspace != null;
    final chatTitle =
        _chatStays(connection, view) && chatHasHeader(ref, _host.id);
    final typing = MediaQuery.viewInsetsOf(context).bottom > 0;
    final body = SafeArea(
      child: Column(
        children: [
          if (!chatTitle)
            PhoneHeader(
              // The other pages have a title of their own.
              title: onTabs ? workspace.name : _host.name,
              subtitle: onTabs
                  ? [?project?.name, ?workspace.branch].join(' / ')
                  : workspace?.name,
              onProjects: _toggleSidebar,
              // A chat keeps its room, the files are a page away.
              onPanel: workspace == null || view == .chats
                  ? null
                  : _openPanelDrawer,
              onMore: (button) => _showMore(button, workspace),
            ),
          if (view == .chats &&
              ref.watch(
                openChatsProvider(_host.id)
                    .select((tabs) => tabs.files.isNotEmpty),
              ))
            _chatStrip(),
          Expanded(child: _center(connection, catalog, workspace, view)),
          // The keyboard needs the room more.
          if (!typing) PhoneNavigation(runtimeId: _host.id, onChoose: _choose),
        ],
      ),
    );
    return PopScope(
      canPop: !typing,
      onPopInvokedWithResult: (left, _) {
        if (!left && typing) FocusManager.instance.primaryFocus?.unfocus();
      },
      child: body,
    );
  }

  void _showMore(BuildContext button, WorkspaceSummary? workspace) {
    final workspaces = _workspaceCommands;
    final archives =
        workspaces != null &&
        workspaces.canChange &&
        workspaces.client.supportsWorkspaceArchive;
    final device = _hostDevice();
    final entries = <MenuEntry>[
      if (workspace != null)
        .new(
          label: 'Quick Open',
          icon: LucideIcons.file,
          onSelected: _showQuickOpen,
        ),
      .new(
        label: 'Automations',
        icon: LucideIcons.calendarClock,
        onSelected: () => _showView(.automations),
      ),
      if (archives)
        .new(
          label: 'Archived Workspaces',
          icon: LucideIcons.archive,
          onSelected: () => unawaited(_showArchived()),
        ),
      .new(
        label: 'Command Palette',
        icon: LucideIcons.keyboard,
        onSelected: _showPalette,
      ),
      .new(
        label: 'Settings',
        icon: LucideIcons.settings,
        onSelected: _showSettings,
      ),
      .new(
        label: 'Host Details',
        icon: LucideIcons.monitor,
        onSelected: _showHostDetails,
      ),
      if (device != null)
        .new(
          label: 'Rename Host',
          icon: LucideIcons.pencil,
          onSelected: () => unawaited(_renameHost(device)),
        ),
      .new(
        label: 'My Hosts',
        icon: LucideIcons.monitor,
        onSelected: _showHosts,
      ),
    ];
    unawaited(showMenuBelow(button, entries));
  }

  Widget _collapsedProjects(WorkspaceSummary? workspace) => CollapsedProjects(
    runtimeId: _host.id,
    activeProjectId: workspace?.projectId,
    onExpand: _toggleSidebar,
    onAdd:
        ref
                .watch(hostConnectionProvider(_host.id))
                .value
                ?.supportsProjectManagement ??
            false
        ? () {
            if (_workspaceCommands case final workspaces?) {
              unawaited(ProjectCommands(workspaces).add());
            }
          }
        : null,
  );

  Widget _center(
    AsyncValue<MobileRuntimeClient> connection,
    AsyncValue<HostCatalog> catalog,
    WorkspaceSummary? workspace,
    WorkbenchView view,
  ) {
    final lost = connection.isLoading || connection.hasError;
    final keptChat = _chatStays(connection, view);
    if (connection.error case final error?
        when !connection.isLoading && !keptChat) {
      return AleraEmptyState(
        icon: LucideIcons.unplug,
        message: context.tr(errorText(error)),
        action: FilledButton(
          onPressed: () => ref.invalidate(hostConnectionProvider(_host.id)),
          child: const Tr('Reconnect'),
        ),
      );
    }
    final client = connection.value;
    if (client == null || connection.isLoading && !keptChat) {
      return const Center(child: ManagementSpinner.indeterminate());
    }
    return Stack(
      fit: .expand,
      children: [
        // Terminals stay attached below the other pages, and their tabs stay
        // in reach above a chat.
        if (!lost)
          Offstage(
            offstage: view != .workspace && (view != .chats || _phone),
            child: ExcludeFocus(
              excluding: view != .workspace,
              child: _tabs(client, catalog, workspace, view),
            ),
          ),
        if (lost && !_phone) Align(alignment: .topCenter, child: _chatStrip()),
        if (view == .agents)
          AgentsPage(
            runtimeId: _host.id,
            onOpen: _openWorkspace,
            onHistory: client.supportsAgentHistory
                ? () => _searchHistory(client)
                : null,
          ),
        // A phone goes back to where the reader was, so the chat that led away
        // stays below.
        if (view == .chats || _phone && _wayBack?.view == .chats)
          Positioned.fill(
            key: const ValueKey('chats'),
            top: _phone ? 0 : AleraWebTokens.headerHeight + 1,
            child: Visibility(
              visible: view == .chats,
              maintainState: true,
              child: Material(
                color: AleraTokens.bg,
                child: OpenChatPage(
                  runtimeId: _host.id,
                  workspacePath: workspace?.path,
                  openPlace: workspace == null
                      ? null
                      : ManagementOpenPlace(
                          project: catalog.value?.projects
                              .where((one) => one.id == workspace.projectId)
                              .firstOrNull
                              ?.name,
                          worktree: workspace.name,
                          branch: workspace.branch,
                        ),
                  onOpenTerminal: _openWorkspace,
                  onOpenFile: _phone ? _openChatFile : null,
                  leading: _phone
                      ? PhoneProjectsButton(onPressed: _toggleSidebar)
                      : null,
                  trailing: _phone
                      ? PhoneMoreButton(
                          onMore: (button) => _showMore(button, workspace),
                        )
                      : null,
                ),
              ),
            ),
          ),
        if (view == .automations)
          AutomationsPage(key: ValueKey(_host.id), runtimeId: _host.id),
        if (view == .quotas) QuotasPage(runtimeId: _host.id),
      ],
    );
  }

  /// A chat that was already open stays while the Host is away, with what was
  /// typed into it. Everything else holds on to the lost client.
  bool _chatStays(
    AsyncValue<MobileRuntimeClient> connection,
    WorkbenchView view,
  ) =>
      view == .chats &&
      connection.value != null &&
      (connection.error == null || keepsOpenChat(connection.error!));

  Widget _chatStrip() => Container(
    height: AleraWebTokens.headerHeight,
    color: AleraTokens.surface,
    alignment: .centerLeft,
    padding: const EdgeInsets.only(left: AleraTokens.space8),
    child: ChatTab(runtimeId: _host.id),
  );

  Widget _tabs(
    MobileRuntimeClient client,
    AsyncValue<HostCatalog> catalog,
    WorkspaceSummary? workspace,
    WorkbenchView view,
  ) {
    if (workspace == null) {
      final empty =
          ref.read(workbenchPlaceControllerProvider)?.workspaceId != null &&
              catalog.isLoading
          ? const Center(child: ManagementSpinner.indeterminate())
          : AleraEmptyState(
              icon: LucideIcons.squareTerminal,
              message: context.tr('Select a workspace to open its terminals.'),
              action: _phone
                  ? FilledButton(
                      onPressed: _toggleSidebar,
                      child: const Tr('Projects'),
                    )
                  : null,
            );
      return _phone
          ? empty
          : Column(
              crossAxisAlignment: .stretch,
              children: [
                _chatStrip(),
                const Divider(height: 1, color: AleraTokens.borderSubtle),
                Expanded(child: empty),
              ],
            );
    }
    if (_kept == null || !identical(_areaOf?.$1, client)) {
      _kept?.dispose();
      _kept = KeptTerminals(client: client, work: ref.read(pageWorkProvider));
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
      kept: _kept,
      onScreen: view == .workspace,
      onShow: () => _showView(.workspace),
      // A phone has the chats along the bottom.
      leading: _phone ? null : ChatTab(runtimeId: _host.id),
      onOpenDocument: (document) => _openDocument(workspace.id, document),
    );
  }
}
