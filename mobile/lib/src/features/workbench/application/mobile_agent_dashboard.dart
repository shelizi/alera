import 'package:alera_mobile/src/core/agent_descriptors.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';
import 'package:alera_shared/agent_preview_text.dart';

typedef DashboardAgentIdentity = ({
  String workspaceId,
  String tabId,
  String sessionId,
  String? conversationId,
});

class const MobileAgentDashboardEntry({
  required final AgentPresenceSummary presence,
  required final WorkspaceSummary workspace,
  required final String projectName,
  final bool isPinned = false,
}) {
  String get agentName =>
      canonicalAgentDisplayNames[canonicalAgentId(presence.agentType)] ??
      presence.agentType;

  DashboardAgentIdentity get identity => (
    workspaceId: workspace.id,
    tabId: presence.tabId,
    sessionId: presence.terminalSessionId,
    conversationId: presence.contextOwner?.conversationId,
  );

  WorkspaceAgentGroupKind get kind => workspaceAgentGroupKind(presence);
  bool get needsReview =>
      kind == WorkspaceAgentGroupKind.waiting ||
      kind == WorkspaceAgentGroupKind.blocked;

  // Preserve nanosecond precision from the Host. Do not acknowledge a new
  // completion using a previous timestamp or a reused conversation identity.
  String? get completionRevision {
    if (presence.state != 'done' || kind != WorkspaceAgentGroupKind.done) {
      return null;
    }
    final revision = presence.stateStartedAtRevision;
    if (revision != null) {
      return DateTime.tryParse(revision) == null ? null : revision;
    }
    return presence.stateStartedAt?.toUtc().toIso8601String();
  }

  String get goal {
    final context = presence.contextOverview;
    return agentPreviewText(
      [
        context?.goal,
        context?.initialGoal,
        presence.prompt,
        presence.lastAssistantMessage,
      ].whereType<String>().firstWhere(
        (text) => text.trim().isNotEmpty,
        orElse: () => '',
      ),
    );
  }

  String get progress {
    final context = presence.contextOverview;
    return agentPreviewText(
      [
        context?.overallSummary,
        context?.reportSummary,
        context?.progress,
        context?.currentFocus,
      ].whereType<String>().firstWhere(
        (text) => text.trim().isNotEmpty,
        orElse: () => '',
      ),
    );
  }

  String get searchDocument => <String>[
    projectName,
    workspace.name,
    workspace.branch ?? '',
    agentName,
    presence.agentType,
    presence.state,
    if (presence.interrupted == true) 'interrupted',
    presence.prompt,
    presence.lastAssistantMessage ?? '',
    presence.contextOverview?.goal ?? '',
    presence.contextOverview?.currentFocus ?? '',
    presence.contextOverview?.initialGoal ?? '',
    presence.contextOverview?.progress ?? '',
    presence.contextOverview?.overallSummary ?? '',
    presence.contextOverview?.reportSummary ?? '',
  ].join('\n');

  bool matches(List<String> terms) {
    if (terms.isEmpty) return true;
    final searchable = searchDocument.toLowerCase();
    return terms.every(searchable.contains);
  }
}

class const MobileAgentDashboardGroup({
  required final WorkspaceAgentGroupKind kind,
  required final List<MobileAgentDashboardEntry> entries,
});

/// Local presentation receipts for one paired Host route. Nothing here
/// mutates a terminal, and acknowledgements never survive a changed run.
class MobileAgentDashboardViewState {
  final _hidden = <DashboardAgentIdentity>{};
  final _hiddenCompletions = <DashboardAgentIdentity, String>{};
  final _read = <DashboardAgentIdentity, String>{};
  final _expanded = <DashboardAgentIdentity>{};

  /// Told about every completion marked here, so the Host can keep it.
  void Function(MobileAgentDashboardEntry entry, bool read)? onRead;

  /// The Host knows what was read in other windows and on other devices. A
  /// completion it has not listed yet keeps the state of this view.
  void followHost(
    Iterable<MobileAgentDashboardEntry> entries,
    Map<String, MobileAgentActivity> activity,
  ) {
    for (final entry in entries) {
      final revision = entry.completionRevision;
      final known = activity[entry.presence.tabId];
      if (revision == null ||
          known == null ||
          known.sessionId != entry.presence.terminalSessionId ||
          known.finishedAt != entry.presence.stateStartedMicroseconds) {
        continue;
      }
      if (known.unread) {
        _read.remove(entry.identity);
      } else {
        _read[entry.identity] = revision;
      }
    }
  }

  int get hiddenCount => {..._hidden, ..._hiddenCompletions.keys}.length;
  bool isHidden(MobileAgentDashboardEntry entry) =>
      _hidden.contains(entry.identity) ||
      (entry.completionRevision != null &&
          _hiddenCompletions[entry.identity] == entry.completionRevision);
  bool isExpanded(MobileAgentDashboardEntry entry) =>
      _expanded.contains(entry.identity);
  bool isUnread(MobileAgentDashboardEntry entry) =>
      entry.completionRevision != null &&
      _read[entry.identity] != entry.completionRevision;

  void reconcile(Iterable<MobileAgentDashboardEntry> entries) {
    final live = {for (final entry in entries) entry.identity: entry};
    _hidden.removeWhere((identity) => !live.containsKey(identity));
    _hiddenCompletions.removeWhere(
      (identity, revision) => live[identity]?.completionRevision != revision,
    );
    _expanded.removeWhere((identity) => !live.containsKey(identity));
    _read.removeWhere(
      (identity, revision) => live[identity]?.completionRevision != revision,
    );
  }

  void toggleHidden(MobileAgentDashboardEntry entry) {
    if (isHidden(entry)) {
      _hidden.remove(entry.identity);
      _hiddenCompletions.remove(entry.identity);
    } else {
      _hidden.add(entry.identity);
    }
  }

  void toggleExpanded(MobileAgentDashboardEntry entry) {
    if (!_expanded.add(entry.identity)) _expanded.remove(entry.identity);
  }

  bool setRead(
    MobileAgentDashboardEntry observed,
    MobileAgentDashboardEntry current,
    bool read,
  ) {
    final revision = observed.completionRevision;
    if (revision == null ||
        current.identity != observed.identity ||
        current.completionRevision != revision) {
      return false;
    }
    if (read) {
      _read[current.identity] = revision;
    } else {
      _read.remove(current.identity);
    }
    onRead?.call(current, read);
    return true;
  }

  /// Batch hiding acknowledges only this completion. A later active run or
  /// completion appears again; deliberate per-card hides remain independent.
  bool setCompletionHidden(
    MobileAgentDashboardEntry observed,
    MobileAgentDashboardEntry current,
    bool hidden,
  ) {
    final revision = observed.completionRevision;
    if (revision == null ||
        current.identity != observed.identity ||
        current.completionRevision != revision) {
      return false;
    }
    if (hidden) {
      _read[current.identity] = revision;
      _hiddenCompletions[current.identity] = current.completionRevision!;
      onRead?.call(current, true);
    } else {
      _hidden.remove(current.identity);
      _hiddenCompletions.remove(current.identity);
    }
    return true;
  }

  List<MobileAgentDashboardGroup> visibleGroups(
    List<MobileAgentDashboardGroup> groups, {
    required String query,
    required bool needsReviewOnly,
    required bool showHidden,
  }) {
    final terms = query
        .toLowerCase()
        .split(RegExp(r'\s+'))
        .where((term) => term.isNotEmpty)
        .toList();
    return [
      for (final group in groups)
        MobileAgentDashboardGroup(
          kind: group.kind,
          entries: _ordered(
            group.entries
                .where(
                  (entry) =>
                      (!needsReviewOnly || entry.needsReview) &&
                      (needsReviewOnly || showHidden || !isHidden(entry)) &&
                      entry.matches(terms),
                )
                .toList(),
            group.kind,
          ),
        ),
    ];
  }

  List<MobileAgentDashboardEntry> _ordered(
    List<MobileAgentDashboardEntry> entries,
    WorkspaceAgentGroupKind kind,
  ) {
    final ordered = [
      ...entries.where((entry) => entry.isPinned),
      ...entries.where((entry) => !entry.isPinned),
    ];
    if (kind != WorkspaceAgentGroupKind.done) return ordered;
    // Completion attention wins over pins. Within each read/unread bucket
    // the shared pin and original newest-first order are preserved.
    return [
      ...ordered.where(isUnread),
      ...ordered.where((entry) => !isUnread(entry)),
    ];
  }
}

/// Projects one authenticated Host snapshot across its projects. No new RPCs
/// or terminal ownership changes are needed.
List<MobileAgentDashboardGroup> buildMobileAgentDashboard({
  required Iterable<WorkspaceSummary> workspaces,
  required Iterable<ProjectSummary> projects,
  required Iterable<AgentPresenceSummary> presence,
  Set<MobileTerminalPinIdentity>? pinnedTerminalTabs,
  String query = '',
}) {
  return MobileAgentDashboardIndex(
    workspaces: workspaces,
    projects: projects,
    presence: presence,
    pinnedTerminalTabs: pinnedTerminalTabs,
  ).search(query);
}

/// Group and sort once per confirmed snapshot. Search keeps the original
/// urgency and recency order without rebuilding the projection per keystroke.
class MobileAgentDashboardIndex {
  MobileAgentDashboardIndex({
    required Iterable<WorkspaceSummary> workspaces,
    required Iterable<ProjectSummary> projects,
    required Iterable<AgentPresenceSummary> presence,
    Set<MobileTerminalPinIdentity>? pinnedTerminalTabs,
  }) : _groups = _prepareDashboard(
         workspaces: workspaces,
         projects: projects,
         presence: presence,
         pinnedTerminalTabs: pinnedTerminalTabs,
       ) {
    _kindByEntry = {
      for (final group in _groups)
        for (final entry in group.entries) entry: group.kind,
    };
    index = MobileSearchIndex(
      _kindByEntry.keys,
      (entry) => entry.searchDocument,
    );
  }
  final List<MobileAgentDashboardGroup> _groups;
  late final Map<MobileAgentDashboardEntry, WorkspaceAgentGroupKind>
  _kindByEntry;
  late final MobileSearchIndex<MobileAgentDashboardEntry> index;

  List<MobileAgentDashboardGroup> search(String query) {
    if (MobileSearchIndex.terms(query).isEmpty) return _groups;
    final matching = index.search(query);
    final byKind = <WorkspaceAgentGroupKind, List<MobileAgentDashboardEntry>>{};
    for (final entry in matching) {
      byKind.putIfAbsent(_kindByEntry[entry]!, () => []).add(entry);
    }
    return [
      for (final kind in WorkspaceAgentGroupKind.values)
        if (byKind[kind] case final entries?)
          MobileAgentDashboardGroup(
            kind: kind,
            entries: List.unmodifiable(entries),
          ),
    ];
  }
}

List<MobileAgentDashboardGroup> _prepareDashboard({
  required Iterable<WorkspaceSummary> workspaces,
  required Iterable<ProjectSummary> projects,
  required Iterable<AgentPresenceSummary> presence,
  Set<MobileTerminalPinIdentity>? pinnedTerminalTabs,
}) {
  final workspaceById = <String, WorkspaceSummary>{
    for (final workspace in workspaces)
      if (!workspace.isArchived) workspace.id: workspace,
  };
  final projectById = <String, String>{
    for (final project in projects) project.id: project.name,
  };
  final sorted = presence.toList()
    ..sort((left, right) {
      final leftAt = left.updatedAt ?? left.stateStartedAt;
      final rightAt = right.updatedAt ?? right.stateStartedAt;
      if (leftAt != null && rightAt == null) return -1;
      if (leftAt == null && rightAt != null) return 1;
      final byDate = leftAt == null ? 0 : rightAt!.compareTo(leftAt);
      if (byDate != 0) return byDate;
      return left.terminalSessionId.compareTo(right.terminalSessionId);
    });
  final entries = <String, MobileAgentDashboardEntry>{};
  for (final status in sorted) {
    final workspace = workspaceById[status.workspaceId];
    if (workspace == null ||
        status.tabId.isEmpty ||
        status.terminalSessionId.isEmpty ||
        entries.containsKey(status.terminalSessionId)) {
      continue;
    }
    entries[status.terminalSessionId] = MobileAgentDashboardEntry(
      presence: status,
      workspace: workspace,
      projectName: projectById[workspace.projectId] ?? workspace.projectId,
      isPinned: pinnedTerminalTabs?.contains(status.terminalIdentity) == true,
    );
  }
  return [
    for (final group in groupWorkspaceAgentRuns(
      entries.values.map((entry) => entry.presence).toList(growable: false),
    ))
      MobileAgentDashboardGroup(
        kind: group.kind,
        entries: List<MobileAgentDashboardEntry>.unmodifiable([
          for (final run in group.runs) entries[run.terminalSessionId]!,
        ]),
      ),
  ];
}
