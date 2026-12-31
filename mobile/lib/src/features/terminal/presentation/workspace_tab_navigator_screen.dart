import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/workspace_panel_scope.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/agent_presence_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

enum _TabFilter { all, agents, pinned }

typedef MobileTabNavigatorSelection = ({WorkspaceTabSummary tab, bool actions});

/// Workspace-local switcher. Reads live tab/presence metadata only; never
/// attaches a PTY until the caller selects and verifies one observed tab.
class WorkspaceTabNavigatorScreen extends ConsumerStatefulWidget {
  const WorkspaceTabNavigatorScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.workspaceName,
    required this.selectedTabId,
    required this.canOpen,
    required this.protectedIds,
    this.onChoose,
  });

  final String hostId;
  final String workspaceId;
  final String workspaceName;
  final String? selectedTabId;
  final bool Function(WorkspaceTabSummary) canOpen;
  final Set<String> protectedIds;
  final ValueChanged<MobileTabNavigatorSelection>? onChoose;

  @override
  ConsumerState<WorkspaceTabNavigatorScreen> createState() =>
      _WorkspaceTabNavigatorScreenState();
}

class _WorkspaceTabNavigatorScreenState
    extends ConsumerState<WorkspaceTabNavigatorScreen> {
  final _query = TextEditingController();
  _TabFilter _filter = _TabFilter.all;

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  String _agent(WorkspaceTabSummary tab, AgentPresenceSummary? presence) =>
      presence?.agentType ??
      (tab.payload['agentType'] is String
          ? tab.payload['agentType'] as String
          : '');

  String _kind(WorkspaceTabSummary tab) => switch (tab.kind) {
    'terminal' => 'Terminal',
    'editor' => 'Editor',
    'markdownViewer' => 'Markdown',
    'gitDiff' => 'Git Diff',
    'gitHistory' => 'Git History',
    'pdf' => 'PDF',
    'browser' => 'Browser',
    'webPreview' => 'Web Preview',
    _ => tab.kind,
  };

  IconData _icon(WorkspaceTabSummary tab) => switch (tab.kind) {
    'terminal' => Icons.terminal,
    'editor' => Icons.description_outlined,
    'markdownViewer' => Icons.article_outlined,
    'gitDiff' => Icons.difference_outlined,
    'gitHistory' => Icons.account_tree_outlined,
    'pdf' => Icons.picture_as_pdf_outlined,
    'browser' || 'webPreview' => Icons.language,
    _ => Icons.tab,
  };

  void _choose(WorkspaceTabSummary tab, {required bool actions}) {
    final selection = (tab: tab, actions: actions);
    final onChoose = widget.onChoose;
    if (onChoose != null) {
      onChoose(selection);
    } else {
      Navigator.of(context).pop(selection);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tabs = ref.watch(
      tabsControllerProvider(widget.hostId, widget.workspaceId),
    );
    final presence =
        ref.watch(agentPresenceControllerProvider(widget.hostId)).value ??
        const <AgentPresenceSummary>[];
    final byId = <String, AgentPresenceSummary>{
      for (final item in presence)
        if (item.workspaceId == widget.workspaceId) item.tabId: item,
    };
    final all = (tabs.value ?? const <WorkspaceTabSummary>[])
        .where((tab) => tab.workspaceId == widget.workspaceId)
        .toList();
    final ordered = [
      ...all.where((tab) => tab.isPinned),
      ...all.where((tab) => !tab.isPinned),
    ];
    final query = _query.text.trim().toLowerCase();
    AgentPresenceSummary? presenceFor(WorkspaceTabSummary tab) {
      final item = byId[tab.id];
      return item?.terminalSessionId == tab.terminalSessionId ? item : null;
    }

    final visible = ordered.where((tab) {
      final agent = _agent(tab, presenceFor(tab));
      if (_filter == _TabFilter.agents && (!tab.isTerminal || agent.isEmpty)) {
        return false;
      }
      if (_filter == _TabFilter.pinned && !tab.isPinned) return false;
      return [
        tab.displayTitle,
        tab.title,
        _kind(tab),
        agent,
        tab.payload['filePath']?.toString() ?? '',
      ].any((value) => value.toLowerCase().contains(query));
    }).toList();
    final available = tabs is AsyncData<List<WorkspaceTabSummary>>;
    final embedded = WorkspacePanelScope.maybeOf(context) != null;
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    return Scaffold(
      appBar: AppBar(
        automaticallyImplyLeading: widget.onChoose == null,
        centerTitle: embedded ? false : null,
        toolbarHeight: embedded ? AleraTokens.minTapTarget : null,
        titleSpacing: embedded ? AleraTokens.space12 : null,
        titleTextStyle: embedded
            ? Theme.of(context).textTheme.titleSmall
            : null,
        title: const MobileText('Workspace tabs'),
        actions: const [WorkspacePanelActions()],
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (!embedded)
              Padding(
                padding: const EdgeInsets.fromLTRB(
                  AleraTokens.space12,
                  AleraTokens.space6,
                  AleraTokens.space12,
                  0,
                ),
                child: Text(
                  widget.workspaceName,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.titleSmall,
                ),
              ),
            Padding(
              padding: const EdgeInsets.fromLTRB(
                AleraTokens.space12,
                AleraTokens.space8,
                AleraTokens.space12,
                0,
              ),
              child: TextField(
                controller: _query,
                textInputAction: TextInputAction.search,
                onChanged: (_) => setState(() {}),
                decoration: InputDecoration(
                  isDense: true,
                  hintText: mobileText(context, 'Find a tab'),
                  prefixIcon: const Icon(
                    Icons.search,
                    size: AleraTokens.space20,
                  ),
                  suffixIcon: _query.text.isEmpty
                      ? null
                      : IconButton(
                          tooltip: mobileText(context, 'Clear tab filter'),
                          icon: const Icon(Icons.clear),
                          onPressed: () => setState(_query.clear),
                        ),
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: Row(
                children: [
                  Expanded(
                    child: SingleChildScrollView(
                      scrollDirection: Axis.horizontal,
                      child: Row(
                        spacing: AleraTokens.space6,
                        children: [
                          for (final filter in _TabFilter.values)
                            ChoiceChip(
                              showCheckmark: false,
                              labelPadding: const EdgeInsets.symmetric(
                                horizontal: AleraTokens.space4,
                              ),
                              label: MobileText(switch (filter) {
                                _TabFilter.all => 'All',
                                _TabFilter.agents => 'Agents',
                                _TabFilter.pinned => 'Pinned',
                              }),
                              selected: filter == _filter,
                              onSelected: (_) =>
                                  setState(() => _filter = filter),
                            ),
                        ],
                      ),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Text(
                    visible.length == all.length
                        ? '${all.length}'
                        : '${visible.length} / ${all.length}',
                    semanticsLabel: mobileText(
                      context,
                      '{visible} of {total} tabs',
                      {'visible': visible.length, 'total': all.length},
                    ),
                    style: muted,
                  ),
                ],
              ),
            ),
            if (tabs.isLoading) const LinearProgressIndicator(minHeight: 2),
            if (tabs.hasError)
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: Row(
                  children: [
                    const Expanded(child: MobileText('Tab list unavailable')),
                    TextButton(
                      onPressed: () => ref.invalidate(
                        tabsControllerProvider(
                          widget.hostId,
                          widget.workspaceId,
                        ),
                      ),
                      child: const MobileText('Retry'),
                    ),
                  ],
                ),
              ),
            const Divider(height: 1),
            Expanded(
              child: visible.isEmpty
                  ? Center(
                      child: Text(
                        tabs.isLoading ? 'Loading tabs…' : 'No matching tabs',
                      ),
                    )
                  : ListView.builder(
                      keyboardDismissBehavior:
                          ScrollViewKeyboardDismissBehavior.onDrag,
                      itemCount: visible.length,
                      itemBuilder: (context, index) {
                        final tab = visible[index];
                        final status = presenceFor(tab);
                        final agent = _agent(tab, status);
                        final current = widget.selectedTabId == tab.id;
                        final supported = widget.canOpen(tab);
                        final path = tab.payload['filePath'];
                        return ListTile(
                          key: ValueKey('navigator-tab-${tab.id}'),
                          selected: current,
                          selectedTileColor: AleraTokens.accentSubtle,
                          minTileHeight: AleraTokens.space48,
                          minVerticalPadding: AleraTokens.space4,
                          minLeadingWidth: 0,
                          horizontalTitleGap: AleraTokens.space12,
                          contentPadding: const EdgeInsets.only(
                            left: AleraTokens.space12,
                          ),
                          leading: SizedBox(
                            width: AleraTokens.space24,
                            child: Center(
                              child: status != null
                                  ? AgentRunStateIndicator(status: status)
                                  : agent.isEmpty
                                  ? Icon(_icon(tab), size: AleraTokens.space20)
                                  : AgentIdentityIcon(
                                      agentType: agent,
                                      size: AleraTokens.space20,
                                      showTooltip: false,
                                    ),
                            ),
                          ),
                          title: Text(
                            tab.displayTitle,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(
                            [
                              if (widget.protectedIds.contains(tab.id))
                                mobileText(context, 'Unsaved or pending input'),
                              if (!supported)
                                mobileText(context, 'Desktop-only'),
                              if (tab.isPinned) mobileText(context, 'Pinned'),
                              if (agent.isEmpty)
                                mobileText(context, _kind(tab))
                              else
                                agentDisplayName(agent),
                              if (status != null) status.state,
                              if (path is String && path.isNotEmpty) path,
                            ].join(' · '),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: muted,
                          ),
                          onTap: available && supported
                              ? () => _choose(tab, actions: false)
                              : null,
                          onLongPress: available
                              ? () => _choose(tab, actions: true)
                              : null,
                          trailing: IconButton(
                            tooltip: mobileText(context, 'Actions for {name}', {
                              'name': tab.displayTitle,
                            }),
                            icon: const Icon(Icons.more_vert),
                            onPressed: available
                                ? () => _choose(tab, actions: true)
                                : null,
                          ),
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
