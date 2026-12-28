import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter_riverpod/misc.dart';

const fixtureHost = 'host';

ProjectSummary project(String id, {String kind = 'gitRepository'}) =>
    .new(id: id, name: id, repoPath: '/$id', kind: kind);

WorkspaceSummary workspace(
  String id, {
  String project = 'alera',
  bool main = false,
  bool pinned = false,
  bool archived = false,
  String? parent,
  String? section,
  List<String> tags = const [],
}) => .new(
  id: id,
  projectId: project,
  name: id,
  path: '/$project/$id',
  branch: 'feat/$id',
  kind: main ? 'main' : 'linked',
  isPinned: pinned,
  parentWorkspaceId: parent,
  sectionId: section,
  tagIds: tags,
  tagNames: tags,
  archivedAt: archived ? .utc(2026) : null,
);

AgentPresenceSummary agent(
  String tabId,
  String workspaceId, {
  String state = 'working',
  String type = 'claude',
  String? tool,
  String? answer,
}) => .new(
  terminalSessionId: tabId,
  workspaceId: workspaceId,
  tabId: tabId,
  agentType: type,
  state: state,
  stateStartedAt: DateTime.now().toUtc(),
  updatedAt: DateTime.now().toUtc(),
  toolName: tool,
  lastAssistantMessage: answer,
);

WorkspaceSectionSummary section(String id) => .fromJson({
  'id': id,
  'name': id,
  'createdAt': '2026-01-01T00:00:00Z',
  'updatedAt': '2026-01-01T00:00:00Z',
});

/// A Host with a fixed catalog that records what it is asked to change.
class FixtureClient(var WorkspaceSidebarSnapshot snapshot)
    implements MobileRuntimeClient {
  final calls = <String>[];

  // Without management, so the Bots only say that the Host is too old.
  @override
  Set<String> runtimeCapabilities = const {};
  @override
  bool get supportsWorkspaceMutations => true;
  @override
  bool get supportsWorkspaceSidebarParity => true;
  @override
  bool get supportsWorkspaceSections => true;
  @override
  bool get supportsWorkspaceArchive => true;
  @override
  bool get supportsProjectManagement => true;
  @override
  bool get supportsAgentActivity => false;
  @override
  Stream<MobileRuntimeEvent> get events => const .empty();

  @override
  Future<WorkspaceSidebarSnapshot> workspaceSidebarSnapshot() async => snapshot;

  @override
  Future<MobileViewPrefs> loadWorkbenchViewPrefs() async => snapshot.viewPrefs;

  @override
  Future<MobileViewPrefs> updateWorkbenchViewPrefs(
    MobileViewPrefs prefs,
  ) async {
    snapshot = snapshotOf(
      projects: snapshot.projects,
      workspaces: snapshot.workspaces,
      agents: snapshot.agentPresence,
      terminals: snapshot.terminalTabCountByWorkspaceId,
      sections: snapshot.sections,
      tags: snapshot.tags,
      prefs: prefs,
    );
    return prefs;
  }

  @override
  Future<WorkspaceSummary> restoreWorkspace(String workspaceId) async {
    calls.add('restore $workspaceId');
    return snapshot.workspaces.firstWhere((it) => it.id == workspaceId);
  }

  /// Whether nothing is left to commit.
  bool clean = true;

  /// Why the Host does not remove a workspace.
  String? refusal;

  @override
  Future<List<String>> cascadePreview(String workspaceId) async => [
    workspaceId,
  ];

  @override
  Future<MobileGitSyncState> loadWorkspaceGitSyncState(
    String workspaceId,
  ) async => .new(
    workspaceId: workspaceId,
    branch: workspaceId,
    headOid: 'a' * 40,
    upstream: null,
    ahead: null,
    behind: null,
    clean: clean,
    operationInProgress: false,
    remotes: const [],
    remoteBranches: const [],
    remoteBranchesTruncated: false,
  );

  @override
  Future<void> removeManagedWorkspace(
    String workspaceId, {
    bool? deleteBranch,
    String? expectedCleanPath,
  }) async {
    if (refusal case final reason?) throw StateError(reason);
    calls.add('remove $workspaceId, branch too: $deleteBranch');
  }

  /// The commit of a branch that is nowhere else.
  String? unmergedTip;

  @override
  bool get supportsBranchRemoval =>
      runtimeCapabilities.contains(workspaceRemovalBranchChoiceCapability);

  @override
  Future<void> removeManagedWorkspaceAndBranch(
    String workspaceId,
    WorkspaceBranchRemoval branchRemoval,
  ) async {
    if (refusal case final reason?) throw StateError(reason);
    final confirmed = branchRemoval.confirmedUnmergedTip;
    if (unmergedTip case final tip? when tip != confirmed) {
      throw WorkspaceBranchNotMergedException(
        branch: 'feat/$workspaceId',
        tip: tip,
        commits: 2,
      );
    }
    calls.add('remove $workspaceId and its branch, confirmed $confirmed');
  }

  @override
  Future<void> setWorkspacePinned(String workspaceId, bool isPinned) async =>
      calls.add('pin $workspaceId $isPinned');

  @override
  Object? noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

WorkspaceSidebarSnapshot snapshotOf({
  required List<ProjectSummary> projects,
  required List<WorkspaceSummary> workspaces,
  List<AgentPresenceSummary> agents = const [],
  Map<String, int> terminals = const {},
  List<WorkspaceSectionSummary> sections = const [],
  List<WorkspaceTagSummary> tags = const [],
  MobileViewPrefs prefs = const .new(supportsManualOrder: true),
}) => .new(
  projects: projects,
  workspaces: workspaces,
  sections: sections,
  tags: tags,
  activity: const {},
  viewPrefs: prefs,
  confirmWorkspaceRemoval: true,
  agentPresence: agents,
  terminalTabCountByWorkspaceId: terminals,
);

class _Connection(final MobileRuntimeClient client) extends HostConnection {
  @override
  Future<MobileRuntimeClient> build(String runtimeId) async => client;
}

class _Layouts implements WorkbenchLayoutStore {
  String? saved;
  @override
  String? read() => saved;
  @override
  void write(String layout) => saved = layout;
}

class _Places implements WorkbenchPlaceStore {
  String? saved;
  @override
  String? read() => saved;
  @override
  void write(String? place) => saved = place;
}

List<Override> fixtureOverrides(MobileRuntimeClient client) => [
  hostConnectionProvider.overrideWith2((_) => _Connection(client)),
  workbenchLayoutStoreProvider.overrideWithValue(_Layouts()),
  workbenchPlaceStoreProvider.overrideWithValue(_Places()),
];
