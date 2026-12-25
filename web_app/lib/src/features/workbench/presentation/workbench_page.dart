import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_side_panel.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_area.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_sidebar.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Desktop-style layout: workspaces, terminals, changes and files. The side panels turn
/// into drawers when the window is too narrow for them.
class const WorkbenchPage({
  super.key,
  required final CloudRuntimeProfile initialHost,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkbenchPage> createState() => _WorkbenchPageState();
}

class _WorkbenchPageState extends ConsumerState<WorkbenchPage> {
  static const _sidebarWidth = 260.0;
  static const _changesWidth = 300.0;
  static const _sidebarBreakpoint = 800.0;
  static const _changesBreakpoint = 1100.0;

  late CloudRuntimeProfile _host = widget.initialHost;

  @override
  Widget build(BuildContext context) {
    // Signing out elsewhere must not leave a workbench on the route stack.
    ref.listen(webAccountControllerProvider, (_, session) {
      if (session == null) {
        Navigator.of(context).popUntil((route) => route.isFirst);
      }
    });
    final width = MediaQuery.sizeOf(context).width;
    final showSidebar = width >= _sidebarBreakpoint;
    final showChanges = width >= _changesBreakpoint;
    final connection = ref.watch(hostConnectionProvider(_host.id));
    final workspaceId = ref.watch(
      workbenchPlaceControllerProvider.select((place) => place?.workspaceId),
    );
    final catalog = ref.watch(hostCatalogProvider(_host.id));
    final workspace = catalog.value?.workspaces
        .where(
          (workspace) => workspace.id == workspaceId && !workspace.isArchived,
        )
        .firstOrNull;
    final sidebar = WorkspaceSidebar(
      runtimeId: _host.id,
      selectedId: workspace?.id,
      onSelected: (selected, {tabId}) {
        _openWorkspace(selected, tabId: tabId);
        if (!showSidebar) Navigator.of(context).pop();
      },
    );
    if (workspace != null) {
      ref.watch(workspaceFileWatchProvider(_host.id, workspace.id));
    }
    final changes = workspace == null
        ? const AleraEmptyState(message: 'Select a workspace.')
        : WorkspaceSidePanel(
            key: ValueKey((_host.id, workspace.id)),
            runtimeId: _host.id,
            workspace: workspace,
            onOpen: (document) {
              _openDocument(workspace.id, document);
              if (!showChanges) Navigator.of(context).pop();
            },
          );
    return Scaffold(
      drawer: showSidebar ? null : Drawer(child: SafeArea(child: sidebar)),
      endDrawer: showChanges ? null : Drawer(child: SafeArea(child: changes)),
      appBar: AppBar(
        automaticallyImplyLeading: false,
        // Panels scroll below the bar, not under it.
        scrolledUnderElevation: 0,
        leading: showSidebar
            ? IconButton(
                tooltip: 'My Hosts',
                onPressed: () => Navigator.of(context).pop(),
                icon: const Icon(LucideIcons.arrowLeft),
              )
            : Builder(
                builder: (context) => IconButton(
                  tooltip: 'Workspaces',
                  onPressed: Scaffold.of(context).openDrawer,
                  icon: const Icon(LucideIcons.panelLeft),
                ),
              ),
        title: _hostMenu(connection),
        actions: [
          if (!showChanges)
            Builder(
              builder: (context) => IconButton(
                tooltip: 'Changes and Files',
                onPressed: Scaffold.of(context).openEndDrawer,
                icon: const Icon(LucideIcons.panelRight),
              ),
            ),
        ],
      ),
      body: Row(
        crossAxisAlignment: .stretch,
        children: [
          if (showSidebar) ...[
            SizedBox(width: _sidebarWidth, child: sidebar),
            const VerticalDivider(width: 1),
          ],
          Expanded(
            child: workspaceId != null && workspace == null && catalog.isLoading
                ? const Center(child: CircularProgressIndicator())
                : _center(connection, workspace),
          ),
          if (showChanges) ...[
            const VerticalDivider(width: 1),
            SizedBox(width: _changesWidth, child: changes),
          ],
        ],
      ),
    );
  }

  void _openWorkspace(String workspaceId, {String? tabId}) {
    final place = ref.read(workbenchPlaceControllerProvider.notifier)
      ..openWorkspace(
        workspaceId,
        documents: [
          for (final key in ref.read(documentDraftsProvider).keys)
            if (key.runtimeId == _host.id && key.workspaceId == workspaceId)
              .new(path: key.path),
        ],
      );
    if (tabId != null) place.openTerminal(workspaceId, tabId);
  }

  void _openDocument(String workspaceId, WorkbenchDocument document) {
    final current = ref.read(workbenchPlaceControllerProvider)?.document;
    ref
        .read(workbenchPlaceControllerProvider.notifier)
        .openDocument(
          workspaceId,
          document,
          keepCurrent:
              current != null &&
              current.area == null &&
              ref.read(documentDraftsProvider).containsKey((
                runtimeId: _host.id,
                workspaceId: workspaceId,
                path: current.path,
              )),
        );
  }

  Widget _center(
    AsyncValue<MobileRuntimeClient> connection,
    WorkspaceSummary? workspace,
  ) {
    return switch (connection) {
      AsyncValue(isLoading: true) => const Center(
        child: CircularProgressIndicator(),
      ),
      AsyncValue(error: final error?) => AleraEmptyState(
        icon: LucideIcons.unplug,
        message: '$error',
        action: FilledButton(
          onPressed: () => ref.invalidate(hostConnectionProvider(_host.id)),
          child: const Text('Reconnect'),
        ),
      ),
      AsyncValue(value: final client?) when workspace != null => TerminalArea(
        // A new client means a new connection, so every terminal re-attaches.
        key: ValueKey((client, workspace.id)),
        client: client,
        runtimeId: _host.id,
        workspaceId: workspace.id,
      ),
      _ => const AleraEmptyState(
        icon: LucideIcons.squareTerminal,
        message: 'Select a workspace to open its terminals.',
      ),
    };
  }

  Widget _hostMenu(AsyncValue<MobileRuntimeClient> connection) {
    final hosts = ref.watch(onlineHostsProvider).value ?? [_host];
    return PopupMenuButton<CloudRuntimeProfile>(
      tooltip: 'Switch Host',
      onOpened: () => ref.invalidate(onlineHostsProvider),
      onSelected: (host) {
        ref.read(workbenchPlaceControllerProvider.notifier).openHost(host.id);
        setState(() => _host = host);
      },
      itemBuilder: (_) => [
        for (final host in hosts)
          CheckedPopupMenuItem(
            value: host,
            checked: host.id == _host.id,
            child: Text(host.name),
          ),
      ],
      child: Row(
        mainAxisSize: .min,
        spacing: AleraTokens.space8,
        children: [
          AleraStatusDot(active: connection.hasValue && !connection.hasError),
          Flexible(child: Text(_host.name, overflow: .ellipsis)),
          const Icon(LucideIcons.chevronsUpDown, size: AleraTokens.space16),
        ],
      ),
    );
  }
}
