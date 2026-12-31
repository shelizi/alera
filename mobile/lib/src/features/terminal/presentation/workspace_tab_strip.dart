part of 'workspace_tabs_screen.dart';

List<WorkspaceTabSummary> _orderedTabs(List<WorkspaceTabSummary> tabs) => [
  ...tabs.where((tab) => tab.isPinned),
  ...tabs.where((tab) => !tab.isPinned),
];

class const _TabStrip({
  super.key,
  required final List<WorkspaceTabSummary> tabs,
  required final String? selectedTabId,
  required final bool creating,
  final bool readOnly = false,
  required final Map<String, AgentPresenceSummary> presenceByTabId,
  required final bool Function(WorkspaceTabSummary) canOpenTab,
  required final Set<String> dirtyTabIds,
  required final ValueChanged<WorkspaceTabSummary> onSelect,
  required final ValueChanged<WorkspaceTabSummary> onClose,
  required final ValueChanged<WorkspaceTabSummary> onActions,
  required final VoidCallback onNewTab,
}) extends StatefulWidget {
  @override
  State<_TabStrip> createState() => _TabStripState();
}

class _TabStripState extends State<_TabStrip> {
  final _scroll = ScrollController();
  final _keys = <String, GlobalKey>{};
  final _viewportKey = GlobalKey();
  int _revealRevision = 0;

  @override
  void initState() {
    super.initState();
    _scheduleReveal();
  }

  @override
  void didUpdateWidget(_TabStrip oldWidget) {
    super.didUpdateWidget(oldWidget);
    final before = _orderedTabs(oldWidget.tabs);
    final after = _orderedTabs(widget.tabs);
    if (oldWidget.selectedTabId != widget.selectedTabId ||
        before.length != after.length ||
        before.asMap().entries.any(
          (entry) =>
              entry.key >= after.length ||
              entry.value.id != after[entry.key].id,
        )) {
      _scheduleReveal();
    }
  }

  void _scheduleReveal() {
    final revision = ++_revealRevision;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || revision != _revealRevision || !_scroll.hasClients) {
        return;
      }
      final chip = _keys[widget.selectedTabId]?.currentContext;
      final viewport = _viewportKey.currentContext?.findRenderObject();
      final render = chip?.findRenderObject();
      if (chip == null ||
          viewport is! RenderBox ||
          render is! RenderBox ||
          !render.attached ||
          !render.hasSize ||
          !viewport.hasSize) {
        return;
      }
      final start = render.localToGlobal(Offset.zero, ancestor: viewport).dx;
      if (start >= 0 && start + render.size.width <= viewport.size.width) {
        return;
      }
      unawaited(
        Scrollable.ensureVisible(
          chip,
          alignment: .5,
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOutCubic,
        ),
      );
    });
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final tabs = _orderedTabs(widget.tabs);
    final ids = tabs.map((tab) => tab.id).toSet();
    _keys.removeWhere((id, _) => !ids.contains(id));
    return SizedBox(
      height: AleraTokens.tabStripHeight,
      child: Row(
        children: <Widget>[
          Expanded(
            child: SizedBox(
              key: _viewportKey,
              child: SingleChildScrollView(
                controller: _scroll,
                scrollDirection: Axis.horizontal,
                padding: const EdgeInsets.only(
                  left: AleraTokens.spaceSm,
                  top: AleraTokens.spaceXs,
                  bottom: AleraTokens.spaceXs,
                ),
                child: Row(
                  children: [
                    for (final tab in tabs) ...[
                      KeyedSubtree(
                        key: _keys.putIfAbsent(tab.id, GlobalKey.new),
                        child: _TabChip(
                          tab: tab,
                          selected: tab.id == widget.selectedTabId,
                          interactive: widget.canOpenTab(tab),
                          dirty: widget.dirtyTabIds.contains(tab.id),
                          presence: widget.presenceByTabId[tab.id],
                          readOnly: widget.readOnly,
                          onSelect: widget.onSelect,
                          onClose: widget.onClose,
                          onActions: widget.onActions,
                        ),
                      ),
                      const SizedBox(width: AleraTokens.spaceSm),
                    ],
                  ],
                ),
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.only(left: AleraTokens.spaceSm),
            child: _NewTabButton(
              creating: widget.creating,
              readOnly: widget.readOnly,
              onPressed: widget.onNewTab,
            ),
          ),
        ],
      ),
    );
  }
}

/// New Tab presents the paired Host's installed Agents and saved profiles.
class const _NewTabButton({
  required final bool creating,
  final bool readOnly = false,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return IconButton(
      tooltip: mobileText(context, 'New Tab'),
      onPressed: creating || readOnly ? null : onPressed,
      icon: creating
          ? const SizedBox.square(
              dimension: AleraTokens.spaceLg,
              child: CircularProgressIndicator(
                strokeWidth: AleraTokens.strokeSm,
              ),
            )
          : const Icon(Icons.add),
    );
  }
}

class const _TabChip({
  required final WorkspaceTabSummary tab,
  required final bool selected,
  required final bool interactive,
  required final bool dirty,
  final bool readOnly = false,
  required final AgentPresenceSummary? presence,
  required final ValueChanged<WorkspaceTabSummary> onSelect,
  required final ValueChanged<WorkspaceTabSummary> onClose,
  required final ValueChanged<WorkspaceTabSummary> onActions,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final status = presence;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return GestureDetector(
      onLongPress: readOnly ? null : () => onActions(tab),
      onSecondaryTap: readOnly ? null : () => onActions(tab),
      child: InputChip(
        key: ValueKey('workspace-tab-chip-${tab.id}'),
        // Selection must remain distinct from the Agent's run-state avatar,
        // including while a read-only preview disables chip interaction.
        color: WidgetStatePropertyAll(
          selected
              ? Color.alphaBlend(
                  AleraTokens.accentSubtle,
                  colors.surfaceContainerHigh,
                )
              : colors.surface,
        ),
        side: BorderSide(
          color: selected ? colors.primary : colors.outlineVariant,
          width: AleraTokens.strokeSm,
        ),
        labelStyle: theme.textTheme.labelLarge?.copyWith(
          color: selected ? colors.onSurface : colors.onSurfaceVariant,
          fontWeight: selected ? FontWeight.w600 : FontWeight.w400,
        ),
        deleteIconColor: colors.onSurface,
        showCheckmark: false,
        avatar: status != null
            ? AgentRunStateIndicator(status: status)
            : tab.kind == 'gitHistory'
            ? const Icon(Icons.account_tree_outlined, size: AleraTokens.iconSm)
            : tab.kind == 'gitDiff'
            ? const Icon(Icons.difference_outlined, size: AleraTokens.iconSm)
            : tab.kind == 'markdownViewer'
            ? const Icon(Icons.article_outlined, size: AleraTokens.iconSm)
            : tab.kind == 'webPreview'
            ? const Icon(Icons.language, size: AleraTokens.iconSm)
            : null,
        label: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: _tabTitleMaxWidth(tab.kind)),
          child: Row(
            mainAxisSize: .min,
            children: [
              if (tab.isPinned) ...[
                Tooltip(
                  message: mobileText(context, 'Pinned Tab'),
                  child: const Icon(Icons.push_pin, size: AleraTokens.iconSm),
                ),
                const SizedBox(width: AleraTokens.space4),
              ],
              Flexible(
                child: Text(
                  dirty ? '${tab.displayTitle} •' : tab.displayTitle,
                  maxLines: 1,
                  softWrap: false,
                  overflow: .ellipsis,
                ),
              ),
              if (tab.payload['agentTitleStatus'] == 'generating') ...[
                const SizedBox(width: AleraTokens.space4),
                Tooltip(
                  message: mobileText(context, 'Generating title...'),
                  child: const Icon(
                    Icons.hourglass_top,
                    size: AleraTokens.iconSm,
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
              ],
            ],
          ),
        ),
        selected: selected,
        // Only supported content surfaces can be selected.
        onSelected: interactive && !readOnly ? (_) => onSelect(tab) : null,
        // Only the open tab offers Close: on an unselected chip the target sits
        // next to the one that selects it, and the two are a thumb-width apart.
        onDeleted: !readOnly && selected ? () => onClose(tab) : null,
        deleteButtonTooltipMessage: mobileText(context, 'Close Tab'),
      ),
    );
  }
}

/// The list is being checked, so only a labeled read-only preview can appear.
class const _WorkspaceTabsVerifying({
  required final MobileTerminalReplayCache cache,
  required final Object? cacheKey,
  required final String? sessionId,
  required final Object source,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: cache,
    builder: (context, _) {
      final key = cacheKey;
      final preview = key == null
          ? null
          : cache.previewText(tabId: key, source: source, sessionId: sessionId);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          const LinearProgressIndicator(minHeight: AleraTokens.strokeSm),
          Padding(
            padding: AleraTokens.contentPadding,
            child: MobileText(
              'Checking workspace tabs…',
              key: const ValueKey('workspace-tabs-verifying'),
              style: Theme.of(context).textTheme.labelSmall,
            ),
          ),
          if (preview != null)
            Expanded(
              child: ClipRect(
                child: Align(
                  alignment: Alignment.bottomLeft,
                  child: Padding(
                    padding: AleraTokens.contentPadding,
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        MobileText(
                          'Cached terminal preview · read-only',
                          style: Theme.of(context).textTheme.labelSmall,
                        ),
                        const SizedBox(height: AleraTokens.spaceSm),
                        Flexible(
                          child: Text(
                            preview,
                            key: const ValueKey(
                              'workspace-cached-terminal-preview',
                            ),
                            maxLines: 12,
                            overflow: TextOverflow.clip,
                            style: const TextStyle(
                              fontFamily: AleraTokens.monoFontFamily,
                              color: AleraTokens.foregroundMuted,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
        ],
      );
    },
  );
}

double _tabTitleMaxWidth(String kind) {
  return switch (kind) {
    'editor' ||
    'markdownViewer' ||
    'pdf' ||
    'gitDiff' ||
    'gitHistory' ||
    'webPreview' => AleraTokens.tabTitleMaxWidthEditor,
    'terminal' || 'browser' => AleraTokens.tabTitleMaxWidthTerminal,
    _ => AleraTokens.tabTitleMaxWidthTerminal,
  };
}

class const _EmptyTabs({
  required final bool creating,
  required final VoidCallback onNewTab,
  final bool targetUnavailable = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Center(
      child: Padding(
        padding: AleraTokens.contentPadding,
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            Icon(
              Icons.terminal,
              size: AleraTokens.emptyIcon,
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
            const SizedBox(height: AleraTokens.spaceLg),
            Text(
              targetUnavailable ? 'Terminal unavailable' : 'No tabs yet',
              style: Theme.of(context).textTheme.titleLarge,
            ),
            if (targetUnavailable) ...<Widget>[
              const SizedBox(height: AleraTokens.space8),
              MobileText(
                'Choose another terminal above.',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ],
            const SizedBox(height: AleraTokens.spaceMd),
            FilledButton.icon(
              onPressed: creating ? null : onNewTab,
              icon: const Icon(Icons.add),
              label: const MobileText('New Tab'),
            ),
          ],
        ),
      ),
    );
  }
}
