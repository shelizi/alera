import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_existing_tabs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:flutter/material.dart';

/// Horizontal chip strip for switching across open terminal tabs from multiple
/// projects and worktrees, matching the single-worktree tab strip anatomy.
class CrossProjectTabStrip extends StatefulWidget {
  const CrossProjectTabStrip({
    super.key,
    required this.entries,
    required this.selectedTabId,
    required this.presenceFor,
    required this.onSelect,
    required this.onClose,
    required this.onActions,
    this.creating = false,
    this.onNewAgent,
  });

  final List<MobileExistingTabEntry> entries;
  final String? selectedTabId;
  final AgentPresenceSummary? Function(MobileExistingTabEntry) presenceFor;
  final ValueChanged<MobileExistingTabEntry> onSelect;
  final ValueChanged<MobileExistingTabEntry> onClose;
  final ValueChanged<MobileExistingTabEntry> onActions;
  final bool creating;
  final VoidCallback? onNewAgent;

  @override
  State<CrossProjectTabStrip> createState() => _CrossProjectTabStripState();
}

class _CrossProjectTabStripState extends State<CrossProjectTabStrip> {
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
  void didUpdateWidget(CrossProjectTabStrip oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.selectedTabId != widget.selectedTabId ||
        oldWidget.entries.length != widget.entries.length ||
        oldWidget.entries.asMap().entries.any(
          (item) =>
              item.key >= widget.entries.length ||
              item.value.tab.id != widget.entries[item.key].tab.id,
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
          duration: AleraTokens.durationMid,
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
    final ids = widget.entries.map((entry) => entry.tab.id).toSet();
    _keys.removeWhere((id, _) => !ids.contains(id));
    final projectCount = widget.entries
        .map((entry) => entry.workspace.projectId)
        .toSet()
        .length;
    final showProject = projectCount > 1;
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
                  children: <Widget>[
                    for (final entry in widget.entries) ...<Widget>[
                      KeyedSubtree(
                        key: _keys.putIfAbsent(entry.tab.id, GlobalKey.new),
                        child: _CrossProjectTabChip(
                          entry: entry,
                          selected: entry.tab.id == widget.selectedTabId,
                          showProject: showProject,
                          presence: widget.presenceFor(entry),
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
          if (widget.onNewAgent != null)
            Padding(
              padding: const EdgeInsets.only(left: AleraTokens.spaceSm),
              child: IconButton(
                key: const ValueKey('cross-project-tabs-new-agent'),
                tooltip: mobileText(context, 'New Agent'),
                onPressed: widget.creating ? null : widget.onNewAgent,
                icon: widget.creating
                    ? const SizedBox.square(
                        dimension: AleraTokens.spaceLg,
                        child: CircularProgressIndicator(
                          strokeWidth: AleraTokens.strokeSm,
                        ),
                      )
                    : const Icon(Icons.add),
              ),
            ),
        ],
      ),
    );
  }
}

class _CrossProjectTabChip extends StatelessWidget {
  const _CrossProjectTabChip({
    required this.entry,
    required this.selected,
    required this.showProject,
    required this.presence,
    required this.onSelect,
    required this.onClose,
    required this.onActions,
  });

  final MobileExistingTabEntry entry;
  final bool selected;
  final bool showProject;
  final AgentPresenceSummary? presence;
  final ValueChanged<MobileExistingTabEntry> onSelect;
  final ValueChanged<MobileExistingTabEntry> onClose;
  final ValueChanged<MobileExistingTabEntry> onActions;

  @override
  Widget build(BuildContext context) {
    final tab = entry.tab;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return GestureDetector(
      onLongPress: () => onActions(entry),
      onSecondaryTap: () => onActions(entry),
      child: InputChip(
        key: ValueKey('cross-project-tab-chip-${tab.id}'),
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
        avatar: presence != null
            ? AgentRunStateIndicator(status: presence!)
            : const Icon(Icons.terminal, size: AleraTokens.iconSm),
        label: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: showProject
                ? AleraTokens.tabTitleMaxWidthEditor
                : AleraTokens.tabTitleMaxWidthTerminal,
          ),
          child: Row(
            mainAxisSize: .min,
            children: <Widget>[
              if (tab.isPinned) ...<Widget>[
                Tooltip(
                  message: mobileText(context, 'Pinned Tab'),
                  child: const Icon(Icons.push_pin, size: AleraTokens.iconSm),
                ),
                const SizedBox(width: AleraTokens.space4),
              ],
              if (showProject && entry.projectName.isNotEmpty) ...<Widget>[
                Flexible(
                  flex: 2,
                  child: Text(
                    entry.projectName,
                    maxLines: 1,
                    softWrap: false,
                    overflow: .ellipsis,
                    style: theme.textTheme.labelSmall?.copyWith(
                      color: AleraTokens.foregroundMuted,
                      fontWeight: FontWeight.w500,
                    ),
                  ),
                ),
                Text(
                  ' · ',
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: AleraTokens.foregroundFaint,
                  ),
                ),
              ],
              Flexible(
                flex: 3,
                child: Text(
                  tab.displayTitle,
                  maxLines: 1,
                  softWrap: false,
                  overflow: .ellipsis,
                ),
              ),
              if (tab.payload['agentTitleStatus'] == 'generating') ...<Widget>[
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
        onSelected: (_) => onSelect(entry),
        onDeleted: selected ? () => onClose(entry) : null,
        deleteButtonTooltipMessage: mobileText(context, 'Close Tab'),
      ),
    );
  }
}

enum _CrossProjectTabFilter { all, agents, pinned }

/// Side-panel navigator listing open tabs across all projects so the user can
/// jump to any project's tab without popping the route or evicting warm views.
class CrossProjectTabNavigator extends StatefulWidget {
  const CrossProjectTabNavigator({
    super.key,
    required this.entries,
    required this.selectedTabId,
    required this.presenceFor,
    required this.protectedIds,
    required this.onChoose,
    required this.onActions,
  });

  final List<MobileExistingTabEntry> entries;
  final String? selectedTabId;
  final AgentPresenceSummary? Function(MobileExistingTabEntry) presenceFor;
  final Set<String> protectedIds;
  final ValueChanged<MobileExistingTabEntry> onChoose;
  final ValueChanged<MobileExistingTabEntry> onActions;

  @override
  State<CrossProjectTabNavigator> createState() =>
      _CrossProjectTabNavigatorState();
}

class _CrossProjectTabNavigatorState extends State<CrossProjectTabNavigator> {
  final _query = TextEditingController();
  _CrossProjectTabFilter _filter = _CrossProjectTabFilter.all;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final query = _query.text.trim();
    final visible = widget.entries.where((entry) {
      final presence = widget.presenceFor(entry);
      if (_filter == _CrossProjectTabFilter.agents && presence == null) {
        return false;
      }
      if (_filter == _CrossProjectTabFilter.pinned && !entry.tab.isPinned) {
        return false;
      }
      return entry.matches(query);
    }).toList();
    return Scaffold(
      appBar: AppBar(
        automaticallyImplyLeading: false,
        title: const MobileText('Tabs'),
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.fromLTRB(
                AleraTokens.space12,
                AleraTokens.space8,
                AleraTokens.space12,
                AleraTokens.space4,
              ),
              child: AleraSearchField(
                controller: _query,
                hintText: mobileText(
                  context,
                  'Search title, agent, project, workspace',
                ),
                dense: true,
                onChanged: (_) => setState(() {}),
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: Wrap(
                spacing: AleraTokens.space6,
                children: <Widget>[
                  for (final filter in _CrossProjectTabFilter.values)
                    ChoiceChip(
                      label: MobileText(switch (filter) {
                        _CrossProjectTabFilter.all => 'All',
                        _CrossProjectTabFilter.agents => 'Agents',
                        _CrossProjectTabFilter.pinned => 'Pinned',
                      }),
                      selected: filter == _filter,
                      onSelected: (_) => setState(() => _filter = filter),
                    ),
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(
                AleraTokens.space12,
                AleraTokens.space4,
                AleraTokens.space12,
                AleraTokens.space6,
              ),
              child: Text(
                mobileText(context, '{visible} of {total} tabs', {
                  'visible': visible.length,
                  'total': widget.entries.length,
                }),
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
            const Divider(height: 1),
            Expanded(
              child: visible.isEmpty
                  ? Center(child: Text(mobileText(context, 'No matching tabs')))
                  : ListView.builder(
                      keyboardDismissBehavior:
                          ScrollViewKeyboardDismissBehavior.onDrag,
                      itemCount: visible.length,
                      itemBuilder: (context, index) {
                        final entry = visible[index];
                        final status = widget.presenceFor(entry);
                        final current = widget.selectedTabId == entry.tab.id;
                        return ListTile(
                          key: ValueKey(
                            'cross-project-navigator-tab-${entry.tab.id}',
                          ),
                          selected: current,
                          leading: status == null
                              ? const Icon(Icons.terminal)
                              : AgentIdentityIcon(
                                  agentType: status.agentType,
                                  size: AleraTokens.space24,
                                ),
                          title: Text(
                            entry.tab.displayTitle,
                            maxLines: 2,
                            overflow: .ellipsis,
                          ),
                          subtitle: Text(
                            [
                              '${entry.projectName} / ${entry.workspace.name}',
                              if (current) mobileText(context, 'Current'),
                              if (entry.tab.isPinned)
                                mobileText(context, 'Pinned'),
                              if (widget.protectedIds.contains(entry.tab.id))
                                mobileText(context, 'Unsaved or pending input'),
                            ].join(' · '),
                            maxLines: 2,
                            overflow: .ellipsis,
                          ),
                          trailing: Row(
                            mainAxisSize: .min,
                            children: <Widget>[
                              if (status != null)
                                AgentRunStateIndicator(status: status),
                              IconButton(
                                tooltip: mobileText(
                                  context,
                                  'Actions for {name}',
                                  {'name': entry.tab.displayTitle},
                                ),
                                icon: const Icon(Icons.more_vert),
                                onPressed: () => widget.onActions(entry),
                              ),
                            ],
                          ),
                          onTap: () => widget.onChoose(entry),
                          onLongPress: () => widget.onActions(entry),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }
}
