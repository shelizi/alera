import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/kept_terminals.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_panes.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/domain/tab_order.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/agent_read_receipt.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/new_tab_button.dart';
import 'package:alera_web/src/features/workbench/presentation/pane_view.dart';
import 'package:alera_web/src/features/workbench/presentation/split_glyph.dart';
import 'package:alera_web/src/features/workbench/presentation/tab_strip.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_shortcuts.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_tab_chip.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_tab_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_tab_commands.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The tabs of one workspace, terminals and opened files, in one or more panes.
class const TerminalArea({
  super.key,
  required final MobileRuntimeClient client,
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<WorkbenchDocument> onOpenDocument,

  /// Keeps terminals for coming back. Null ends each one that is left.
  final KeptTerminals? kept,

  /// False while a chat or another page covers the terminals.
  required final bool onScreen,

  /// Brings the terminals back when one of the tabs is chosen.
  final VoidCallback? onShow,

  /// Pinned before the tabs of the first pane.
  final Widget? leading,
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

  /// The last tab that was clicked, to tell a double click.
  (String, DateTime)? _clicked;

  List<WorkbenchItem> get _items => [for (final tab in _tabs) tab.item];

  /// A phone shows one pane, with the tabs of all of them.
  bool get _single => isPhoneSized(MediaQuery.sizeOf(context));

  List<WorkbenchTab> _tabsOf(int pane) {
    if (_single) return _tabs;
    final panes = ref.read(_panesProvider);
    return [
      for (final tab in _tabs)
        if (panes.paneOf(tab.item) == pane) tab,
    ];
  }

  /// What a pane shows: the tab chosen there, or else its first.
  WorkbenchTab? _shownIn(int pane) {
    final chosen = ref.read(_panesProvider).shownIn(pane);
    final tabs = _tabsOf(pane);
    return tabs.where((tab) => tab.item == chosen).firstOrNull ??
        tabs.firstOrNull;
  }

  WorkbenchTab? get _current => _shownIn(ref.read(_panesProvider).focused);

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

  void _focusPane(int pane) {
    if (pane == ref.read(_panesProvider).focused) return;
    _showFirst(pane);
  }

  /// Goes to [pane], also when the tab chosen there is gone.
  void _showFirst(int pane) => switch (_shownIn(pane)) {
    final tab? => _panes.open(tab.item),
    null => _panes.focus(pane),
  };

  /// A second click soon after the first keeps a file that the next one would
  /// replace. Waiting for it would delay every single click.
  void _select(WorkbenchTab tab) {
    widget.onShow?.call();
    _panes.open(tab.item);
    final now = DateTime.now();
    if (_clicked case (final key, final at)
        when key == tab.key && now.difference(at) <= kDoubleTapTimeout) {
      _keep(tab);
    }
    _clicked = (tab.key, now);
  }

  void _keep(WorkbenchTab tab) {
    if (tab.item.document case final document?) {
      ref
          .read(workbenchPlaceControllerProvider.notifier)
          .keepDocument(document);
    }
  }

  /// Opens a new tab in [pane], or in a new one at a [side] of it.
  Future<void> _create(
    Future<String> Function() create, {
    int? pane,
    PaneSide? side,
  }) => _run(() async {
    final tabId = await create();
    if (!mounted) return;
    // Until it is in the list, the new pane would find nothing to show.
    ref.invalidate(_tabsProvider);
    final terminals = await ref.read(_tabsProvider.future);
    if (!mounted) return;
    widget.onShow?.call();
    _panes.put(
      .terminal(tabId),
      pane: pane,
      side: side,
      items: {..._items, for (final tab in terminals) .terminal(tab.id)},
    );
  });

  void _split(PaneSide side, [int? pane]) =>
      unawaited(_create(_commands.createTerminal, pane: pane, side: side));

  Future<void> _close(List<WorkbenchTab> tabs) async {
    if (tabs.isEmpty || _busy || !await _commands.confirmClose(tabs)) return;
    final closed = <String>{};
    final pane = ref.read(_panesProvider).focused;
    await _run(() async {
      try {
        for (final tab in tabs) {
          await _commands.close(tab);
          closed.add(tab.key);
          if (!mounted) return;
        }
      } finally {
        if (mounted) _forget(closed, pane);
      }
    });
  }

  /// Stays in [pane], unless that went away with its last tab.
  void _forget(Set<String> closed, int pane) {
    setState(() {
      _tabs = [
        for (final tab in _tabs)
          if (!closed.contains(tab.key)) tab,
      ];
    });
    _panes.tidy(_items);
    final panes = ref.read(_panesProvider);
    final stays = panes.leaves.any((leaf) => leaf.id == pane);
    _showFirst(stays ? pane : panes.focused);
  }

  Future<void> _rename(WorkspaceTabSummary tab) async {
    final name = await askName(
      context,
      title: 'Change Terminal Title',
      action: 'Change Title',
      label: 'Terminal Title',
      current: tab.displayTitle,
    );
    if (name == null || !mounted) return;
    await _run(() => widget.client.renameTab(tab.id, name));
  }

  void _step(int by) {
    final current = _current;
    if (current == null) return;
    final tabs = _tabsOf(ref.read(_panesProvider).focused);
    final index = tabs.indexWhere((tab) => tab.key == current.key);
    _panes.open(tabs[(index + by) % tabs.length].item);
  }

  /// What the keyboard and the command palette can do here right now.
  WorkbenchCommands commands() {
    final panes = ref.read(_panesProvider);
    final current = _current;
    final tabs = _tabsOf(panes.focused);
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
      if (tabs.length > 1) ...{
        .nextTab: () => _step(1),
        .previousTab: () => _step(-1),
      },
      for (final (index, command) in WorkbenchCommand.tabNumbers.indexed)
        if (index < tabs.length) command: () => _panes.open(tabs[index].item),
      if (tabs.isNotEmpty) .goToLastTab: () => _panes.open(tabs.last.item),
    };
  }

  /// A tab was dropped between the tabs of [pane].
  void _place(WorkbenchTab moved, int pane, int gap) {
    ref
        .read(workbenchLayoutControllerProvider.notifier)
        .orderTabs(
          widget.workspaceId,
          moveTab(
            [for (final tab in _tabs) tab.key],
            moved.key,
            group: [for (final tab in _tabsOf(pane)) tab.key],
            gap: gap,
          ),
        );
    if (ref.read(_panesProvider).paneOf(moved.item) != pane) {
      _panes.put(moved.item, pane: pane, items: _items);
    }
  }

  List<MenuEntry> _menu(WorkbenchTab tab, int pane) => workbenchTabMenu(
    tab: tab,
    group: _tabsOf(pane),
    client: widget.client,
    splits: !_single,
    onSplit: !_busy && ref.read(_panesProvider).canSplit
        ? (side) => _split(side, pane)
        : null,
    onKeep: () => _keep(tab),
    onPin: (terminal) => unawaited(
      _run(() => widget.client.setObservedTabPinned(terminal, !tab.pinned)),
    ),
    onRename: (terminal) => unawaited(_rename(terminal)),
    onAutomaticTitle: (terminal) =>
        unawaited(_run(() => widget.client.useAutomaticTabTitle(terminal))),
    onHistory: (path) => widget.onOpenDocument(.historyOf(path)),
    onClose: (tabs) => unawaited(_close(tabs)),
  );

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
    final place = ref.watch(workbenchPlaceControllerProvider);
    bool modified(WorkbenchDocument open) =>
        open.isFile && (drafts[_commands.keyOf(open)]?.modified ?? false);
    return arrangeTabs(
      [
        for (final tab in terminals)
          WorkbenchTab(
            key: tab.id,
            item: .terminal(tab.id),
            title: tab.displayTitle,
            pinned: tab.isPinned,
            terminal: tab,
            agent: switch (agents[tab.id]) {
              final agent? => .of(agent, activity),
              null => null,
            },
          ),
        for (final open in place?.documents ?? const <WorkbenchDocument>[])
          WorkbenchTab(
            key: open.key,
            item: .document(open),
            title: switch (open) {
              _ when open.isCommitGraph => context.tr('Commit Graph'),
              _ when open.history => context.tr('History: {file}', {
                'file': open.path,
              }),
              WorkbenchDocument(:final comparedBase?, :final comparedHead?) =>
                context.tr('Compare {base}...{head}', {
                  'base': comparedBase,
                  'head': comparedHead,
                }),
              WorkbenchDocument(:final review?) => context.tr(
                'Pull request #{number}',
                {'number': review},
              ),
              WorkbenchDocument(isWholeCommit: true, :final commit?) =>
                context.tr('Commit {id}', {'id': commit.substring(0, 7)}),
              _ => modified(open) ? '${open.name} *' : open.name,
            },
            pinned: false,
            preview:
                open == place?.document &&
                !open.kept &&
                !drafts.containsKey(_commands.keyOf(open)),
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
          ? AleraEmptyState(message: context.tr(errorText(terminals.error!)))
          : const Center(child: ManagementSpinner.indeterminate());
    }
    _tabs = _arranged(items);
    final panes = ref.watch(_panesProvider);
    final ids = {for (final tab in items) tab.id};
    _terminals.removeWhere((id, _) => !ids.contains(id));
    widget.kept?.forgetClosed(widget.workspaceId, ids);
    // Tabs can also be closed on the desktop or in another window.
    if (!_busy && panes.leaves.any((leaf) => _tabsOf(leaf.id).isEmpty)) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && !_busy && ref.read(_panesProvider).isSplit) {
          _panes.tidy(_items);
        }
      });
    }
    Widget column(PaneLeaf leaf) {
      final shown = _shownIn(leaf.id);
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          _strip(panes, leaf.id, shown),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          Expanded(
            // Its tabs stay in reach, but nobody sees what is in them.
            child: Offstage(
              offstage: !widget.onScreen,
              child: _pane(leaf, shown, focused: leaf.id == panes.focused),
            ),
          ),
        ],
      );
    }

    if (_single) {
      return column(
        panes.leaves.firstWhere((leaf) => leaf.id == panes.focused),
      );
    }
    return PaneView(
      layout: panes,
      count: (pane) => _tabsOf(pane).length,
      onFocus: _focusPane,
      onResize: _panes.resize,
      onDrop: (tab, pane, side) =>
          _panes.put(tab.item, pane: pane, side: side, items: _items),
      builder: column,
    );
  }

  Widget _strip(PaneLayout panes, int pane, WorkbenchTab? shown) => TabStrip(
    tabs: _tabsOf(pane),
    active: widget.onScreen ? shown?.key : null,
    leading: pane == panes.leaves.first.id ? widget.leading : null,
    onDrop: (tab, gap) => _place(tab, pane, gap),
    chip: (tab) => WorkbenchTabChip(
      tab: tab,
      active: widget.onScreen && tab.key == shown?.key,
      onSelect: () => _select(tab),
      onClose: _busy ? null : () => unawaited(_close([tab])),
      onContextMenu: (position) =>
          unawaited(showContextMenu(context, position, _menu(tab, pane))),
    ),
    newTab: NewTabButton(
      runtimeId: widget.runtimeId,
      enabled: !_busy,
      onTerminal: () =>
          unawaited(_create(_commands.createTerminal, pane: pane)),
      onAgent: (choice) =>
          unawaited(_create(() => _commands.createAgent(choice), pane: pane)),
    ),
    actions: [
      Builder(
        builder: (button) => IconAction(
          tooltip: 'Pane Actions',
          icon: LucideIcons.ellipsis,
          size: AleraWebTokens.stripButtonSize,
          onPressed: () => unawaited(
            showMenuBelow(button, [
              if (shown?.terminal != null &&
                  widget.client.supportsPromptFileUpload) ...[
                .new(
                  label: 'Attach Files to Prompt',
                  icon: LucideIcons.paperclip,
                  onSelected: ref.read(terminalTransferProvider).pick,
                ),
                MenuEntry.divider,
              ],
              if (!_single)
                ...splitEntries(
                  const [.right, .down, .left, .up],
                  !_busy && shown != null && panes.canSplit
                      ? (side) => _split(side, pane)
                      : null,
                ),
              if (panes.isSplit && !_single) ...[
                MenuEntry.divider,
                .new(
                  label: 'Close Split',
                  icon: LucideIcons.squareX,
                  onSelected: () => _panes.close(pane),
                ),
              ],
            ]),
          ),
        ),
      ),
    ],
  );

  Widget _pane(PaneLeaf leaf, WorkbenchTab? tab, {required bool focused}) {
    if (tab == null) {
      return AleraEmptyState(
        icon: LucideIcons.squareTerminal,
        message: context.tr('This workspace has no terminals yet.'),
        action: FilledButton(
          onPressed: _busy
              ? null
              : () => unawaited(_create(_commands.createTerminal)),
          child: const Tr('New Terminal'),
        ),
      );
    }
    if (tab.item.document case final document?) {
      return DocumentPane(
        key: ValueKey(document),
        runtimeId: widget.runtimeId,
        workspaceId: widget.workspaceId,
        document: document,
        onOpen: widget.onOpenDocument,
      );
    }
    return AgentReadReceipt(
      runtimeId: widget.runtimeId,
      tabId: tab.key,
      visible: widget.onScreen,
      child: TerminalPane(
        key: _terminals.putIfAbsent(tab.key, GlobalKey.new),
        client: widget.client,
        runtimeId: widget.runtimeId,
        workspaceId: widget.workspaceId,
        tabId: tab.key,
        kept: widget.kept,
        focused: focused && widget.onScreen,
        visible: widget.onScreen,
        onFocus: () => _focusPane(leaf.id),
      ),
    );
  }
}
