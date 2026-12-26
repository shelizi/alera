import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_panes.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/domain/tab_order.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/presentation/agent_read_receipt.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/new_tab_button.dart';
import 'package:alera_web/src/features/workbench/presentation/pane_view.dart';
import 'package:alera_web/src/features/workbench/presentation/tab_strip.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_shortcuts.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_tab_chip.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_tab_commands.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The tabs of one workspace, terminals and opened files, in one or more panes.
class const TerminalArea({
  super.key,
  required final MobileRuntimeClient client,
  required final String runtimeId,
  required final String workspaceId,

  /// False while another page covers the terminals.
  required final bool onScreen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<TerminalArea> createState() => TerminalAreaState();
}

class TerminalAreaState extends ConsumerState<TerminalArea> {
  bool _busy = false;
  List<WorkbenchTab> _tabs = const [];

  /// Keep a terminal attached when its pane moves.
  final _terminals = <String, GlobalKey<TerminalPaneState>>{};

  TerminalTabsProvider get _tabsProvider =>
      terminalTabsProvider(widget.runtimeId, widget.workspaceId);

  WorkbenchPanesProvider get _panesProvider =>
      workbenchPanesProvider(widget.runtimeId, widget.workspaceId);

  WorkbenchPanes get _panes => ref.read(_panesProvider.notifier);

  WorkspaceTabCommands get _commands => .new(
    context: context,
    ref: ref,
    client: widget.client,
    runtimeId: widget.runtimeId,
    workspaceId: widget.workspaceId,
  );

  /// What the focused pane shows. Without a choice that is the first tab no
  /// other pane shows.
  WorkbenchTab? get _current {
    final chosen = WorkbenchItem.of(ref.read(workbenchPlaceControllerProvider));
    return _tabs.where((tab) => tab.item == chosen).firstOrNull ??
        _hidden.firstOrNull;
  }

  /// The tabs that no unfocused pane shows.
  Iterable<WorkbenchTab> get _hidden {
    final panes = ref.read(_panesProvider);
    return _tabs.where((tab) => panes.showing(tab.item) == null);
  }

  /// Makes a tab that is only shown by default the chosen one, so that the
  /// panes can remember it.
  void _settle() {
    if (_current case final current?) _panes.open(current.item);
  }

  Future<void> _run(Future<void> Function() action) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await action();
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        ref.invalidate(_tabsProvider);
      }
    }
  }

  /// Opens a new tab in the focused pane, or in a new one at a [side] of it.
  Future<void> _create(Future<String> Function() create, {PaneSide? side}) =>
      _run(() async {
        final tabId = await create();
        if (!mounted) return;
        // Until it is in the list, the new pane would find nothing to show.
        ref.invalidate(_tabsProvider);
        await ref.read(_tabsProvider.future);
        if (!mounted) return;
        if (side == null) return _panes.open(.terminal(tabId));
        _settle();
        _panes.put(.terminal(tabId), side: side);
      });

  void _split(PaneSide side) =>
      unawaited(_create(_commands.createTerminal, side: side));

  Future<void> _close(List<WorkbenchTab> tabs) async {
    if (tabs.isEmpty || _busy || !await _commands.confirmClose(tabs)) return;
    await _run(() async {
      for (final tab in tabs) {
        final panes = ref.read(_panesProvider);
        final pane =
            panes.showing(tab.item)?.id ??
            (tab.key == _current?.key ? panes.focused : null);
        await _commands.close(tab);
        if (!mounted) return;
        if (pane != null) _panes.close(pane);
      }
    });
  }

  Future<void> _rename(WorkspaceTabSummary tab) async {
    final name = await askName(
      context,
      title: 'Rename Tab',
      current: tab.displayTitle,
    );
    if (name == null || !mounted) return;
    await _run(() => widget.client.renameTab(tab.id, name));
  }

  void _step(int by) {
    final current = _current;
    if (current == null) return;
    final index = _tabs.indexWhere((tab) => tab.key == current.key);
    _panes.open(_tabs[(index + by) % _tabs.length].item);
  }

  /// What the keyboard and the command palette can do here right now.
  WorkbenchCommands commands() {
    final panes = ref.read(_panesProvider);
    final current = _current;
    final terminal = _terminals[current?.terminal?.id]?.currentState;
    return {
      if (!_busy) ...{
        .newTerminal: () => unawaited(_create(_commands.createTerminal)),
        if (panes.canSplit && current != null) ...{
          .splitRight: () => _split(.right),
          .splitDown: () => _split(.down),
        },
        if (current != null) .closeTab: () => unawaited(_close([current])),
      },
      .findInTerminal: ?terminal?.search,
      if (panes.isSplit) .closeSplit: () => _panes.close(),
      if (_tabs.length > 1) ...{
        .nextTab: () => _step(1),
        .previousTab: () => _step(-1),
      },
      for (final (index, command) in WorkbenchCommand.tabNumbers.indexed)
        if (index < _tabs.length) command: () => _panes.open(_tabs[index].item),
      if (_tabs.isNotEmpty) .goToLastTab: () => _panes.open(_tabs.last.item),
    };
  }

  void _reorder(WorkbenchTab moved, WorkbenchTab target) => ref
      .read(workbenchLayoutControllerProvider.notifier)
      .orderTabs(
        widget.workspaceId,
        moveTab([for (final tab in _tabs) tab.key], moved.key, target.key),
      );

  void _drop(WorkbenchTab tab, int pane, PaneSide? side) {
    _settle();
    _panes.put(
      tab.item,
      pane: pane,
      side: side,
      spare: _hidden
          .where((other) => other.key != tab.key && other.key != _current?.key)
          .firstOrNull
          ?.item,
    );
  }

  List<MenuEntry> _menu(WorkbenchTab tab) {
    final index = _tabs.indexWhere((other) => other.key == tab.key);
    final others = [
      for (final other in _tabs)
        if (other.key != tab.key && !other.pinned) other,
    ];
    final right = [
      for (final other in _tabs.skip(index + 1))
        if (!other.pinned) other,
    ];
    final terminal = tab.terminal;
    final canSplit = !_busy && ref.read(_panesProvider).canSplit;
    return [
      for (final (side, icon) in const [
        (PaneSide.right, LucideIcons.panelRight),
        (PaneSide.down, LucideIcons.panelBottom),
        (PaneSide.left, LucideIcons.panelLeft),
        (PaneSide.up, LucideIcons.panelTop),
      ])
        .new(
          label: side.label,
          icon: icon,
          onSelected: canSplit
              ? () {
                  _panes.open(tab.item);
                  _split(side);
                }
              : null,
        ),
      MenuEntry.divider,
      if (terminal != null) ...[
        if (widget.client.supportsTabPin && terminal.canPin)
          .new(
            label: tab.pinned ? 'Unpin Tab' : 'Pin Tab',
            icon: tab.pinned ? LucideIcons.pinOff : LucideIcons.pin,
            onSelected: () => unawaited(
              _run(
                () => widget.client.setObservedTabPinned(terminal, !tab.pinned),
              ),
            ),
          ),
        if (widget.client.supportsTabRename)
          .new(
            label: 'Rename',
            icon: LucideIcons.pencil,
            onSelected: () => unawaited(_rename(terminal)),
          ),
        MenuEntry.divider,
      ],
      .new(
        label: 'Close',
        icon: LucideIcons.x,
        onSelected: () => unawaited(_close([tab])),
      ),
      .new(
        label: 'Close Others',
        icon: LucideIcons.copyX,
        onSelected: others.isEmpty ? null : () => unawaited(_close(others)),
      ),
      .new(
        label: 'Close Tabs to the Right',
        icon: LucideIcons.panelRightClose,
        onSelected: right.isEmpty ? null : () => unawaited(_close(right)),
      ),
    ];
  }

  /// Every tab in the order they are drawn.
  List<WorkbenchTab> _arranged(List<WorkspaceTabSummary> terminals) {
    final agents = {
      for (final agent
          in ref
                  .watch(hostCatalogProvider(widget.runtimeId))
                  .value
                  ?.agentsOf(widget.workspaceId) ??
              const <AgentPresenceSummary>[])
        agent.tabId: agent,
    };
    final activity = ref.watch(agentActivityProvider(widget.runtimeId)).value;
    final drafts = ref.watch(documentDraftsProvider);
    final documents =
        ref.watch(workbenchPlaceControllerProvider)?.documents ?? const [];
    return arrangeTabs(
      [
        for (final tab in terminals)
          WorkbenchTab(
            key: tab.id,
            item: .terminal(tab.id),
            title: tab.displayTitle,
            tooltip: tab.displayTitle,
            pinned: tab.isPinned,
            terminal: tab,
            agent: agents[tab.id],
            unread: activity?[tab.id]?.unread ?? false,
          ),
        for (final open in documents)
          WorkbenchTab(
            key: open.key,
            item: .document(open),
            title:
                open.isFile &&
                    (drafts[_commands.keyOf(open)]?.modified ?? false)
                ? '${open.name} *'
                : open.name,
            tooltip: open.path,
            pinned: false,
            icon: open.isFile ? LucideIcons.fileText : LucideIcons.fileDiff,
          ),
      ],
      saved:
          ref.watch(
            workbenchLayoutControllerProvider.select(
              (layout) => layout.tabOrders[widget.workspaceId],
            ),
          ) ??
          const [],
      keyOf: (tab) => tab.key,
      isPinned: (tab) => tab.pinned,
    );
  }

  @override
  Widget build(BuildContext context) {
    final terminals = ref.watch(_tabsProvider);
    final items = terminals.value;
    if (items == null) {
      return terminals.hasError
          ? AleraEmptyState(message: errorText(terminals.error!))
          : const Center(child: CircularProgressIndicator());
    }
    _tabs = _arranged(items);
    final panes = ref.watch(_panesProvider);
    final current = _current;
    final ids = {for (final tab in items) tab.id};
    _terminals.removeWhere((id, _) => !ids.contains(id));
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Container(
          height: AleraWebTokens.headerHeight,
          color: AleraTokens.surfaceVariant,
          child: Row(
            children: [
              Flexible(
                child: TabStrip(
                  selected: current?.key,
                  tabs: [
                    for (final tab in _tabs)
                      (
                        tab.key,
                        WorkbenchTabChip(
                          tab: tab,
                          active: tab.key == current?.key,
                          visible: panes.showing(tab.item) != null,
                          onSelect: () => _panes.open(tab.item),
                          onClose: _busy
                              ? null
                              : () => unawaited(_close([tab])),
                          onContextMenu: (position) => unawaited(
                            showContextMenu(context, position, _menu(tab)),
                          ),
                          onDrop: (moved) => _reorder(moved, tab),
                        ),
                      ),
                  ],
                ),
              ),
              NewTabButton(
                runtimeId: widget.runtimeId,
                enabled: !_busy,
                onTerminal: () => unawaited(_create(_commands.createTerminal)),
                onAgent: (choice) =>
                    unawaited(_create(() => _commands.createAgent(choice))),
              ),
              if (current?.terminal != null &&
                  widget.client.supportsPromptFileUpload)
                IconAction(
                  tooltip: 'Attach Files',
                  icon: LucideIcons.paperclip,
                  onPressed: ref.read(terminalTransferProvider).pick,
                ),
              if (panes.isSplit)
                IconAction(
                  tooltip: 'Close Split',
                  icon: LucideIcons.squareX,
                  onPressed: () => _panes.close(),
                ),
            ],
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: PaneView(
            layout: panes,
            onFocus: (pane) {
              if (pane == panes.focused) return;
              _settle();
              _panes.focus(pane);
            },
            onResize: _panes.resize,
            onDrop: _drop,
            builder: (leaf) => _pane(
              leaf,
              leaf.id == panes.focused
                  ? current
                  : _tabs
                        .where(
                          (tab) =>
                              tab.item == leaf.item && tab.key != current?.key,
                        )
                        .firstOrNull,
              focused: leaf.id == panes.focused,
            ),
          ),
        ),
      ],
    );
  }

  Widget _pane(PaneLeaf leaf, WorkbenchTab? tab, {required bool focused}) {
    if (tab == null) {
      return AleraEmptyState(
        icon: LucideIcons.squareTerminal,
        message: _tabs.isEmpty
            ? 'This workspace has no terminals yet.'
            : 'Drag a tab here.',
        action: _tabs.isEmpty
            ? FilledButton(
                onPressed: _busy
                    ? null
                    : () => unawaited(_create(_commands.createTerminal)),
                child: const Text('New Terminal'),
              )
            : OutlinedButton(
                onPressed: () => _panes.close(leaf.id),
                child: const Text('Close Split'),
              ),
      );
    }
    if (tab.item.document case final document?) {
      return DocumentPane(
        key: ValueKey(document),
        runtimeId: widget.runtimeId,
        workspaceId: widget.workspaceId,
        document: document,
      );
    }
    return AgentReadReceipt(
      runtimeId: widget.runtimeId,
      tabId: tab.key,
      visible: widget.onScreen,
      child: TerminalPane(
        key: _terminals.putIfAbsent(tab.key, GlobalKey.new),
        client: widget.client,
        tabId: tab.key,
        focused: focused && widget.onScreen,
      ),
    );
  }
}
