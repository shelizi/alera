import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/agent_presence_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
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
    _ => tab.kind,
  };

  IconData _icon(WorkspaceTabSummary tab) => switch (tab.kind) {
    'terminal' => Icons.terminal,
    'editor' => Icons.description_outlined,
    'markdownViewer' => Icons.article_outlined,
    'gitDiff' => Icons.difference_outlined,
    'gitHistory' => Icons.account_tree_outlined,
    'pdf' => Icons.picture_as_pdf_outlined,
    'browser' => Icons.language,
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
    return Scaffold(
      appBar: AppBar(
        automaticallyImplyLeading: widget.onChoose == null,
        title: const MobileText('Workspace tabs'),
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 6, 12, 4),
              child: Text(
                widget.workspaceName,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: TextField(
                controller: _query,
                textInputAction: TextInputAction.search,
                onChanged: (_) => setState(() {}),
                decoration: InputDecoration(
                  hintText: mobileText(context, 'Find a tab'),
                  prefixIcon: const Icon(Icons.search),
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
              padding: const EdgeInsets.symmetric(horizontal: 12),
              child: Wrap(
                spacing: 6,
                children: [
                  for (final filter in _TabFilter.values)
                    ChoiceChip(
                      label: MobileText(switch (filter) {
                        _TabFilter.all => 'All',
                        _TabFilter.agents => 'Agents',
                        _TabFilter.pinned => mobileText(context, 'Pinned'),
                      }),
                      selected: filter == _filter,
                      onSelected: (_) => setState(() => _filter = filter),
                    ),
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 4, 12, 6),
              child: Text(
                mobileText(context, '{visible} of {total} tabs', {
                  'visible': visible.length,
                  'total': all.length,
                }),
                style: Theme.of(context).textTheme.bodySmall,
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
                          leading: status == null
                              ? Icon(_icon(tab))
                              : AgentRunStateIndicator(status: status),
                          title: Text(
                            tab.displayTitle,
                            maxLines: 3,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(
                            [
                              mobileText(context, _kind(tab)),
                              if (agent.isNotEmpty) agent,
                              if (status != null) status.state,
                              if (current) mobileText(context, 'Current'),
                              if (tab.isPinned) mobileText(context, 'Pinned'),
                              if (widget.protectedIds.contains(tab.id))
                                mobileText(context, 'Unsaved or pending input'),
                              if (!supported)
                                mobileText(context, 'Desktop-only'),
                              if (path is String && path.isNotEmpty) path,
                            ].join(' · '),
                            maxLines: 3,
                            overflow: TextOverflow.ellipsis,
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
