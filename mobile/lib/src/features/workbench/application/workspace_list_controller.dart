import 'package:alera_mobile/src/features/runtime/domain/workspace_branch_removal.dart';

import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/workspace_section_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/deferred_workspace_setup_launcher.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_refresh_gate.dart';
import 'package:alera_mobile/src/features/workbench/application/sidebar_reload_tally.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_listing_tree.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';
import 'package:logging/logging.dart';

part 'workspace_list_controller.g.dart';

const Set<String> _refreshEvents = <String>{
  'workspaceSectionsChanged',
  'workspacesChanged',
  'workspaceRelationsChanged',
  'workspaceTabsChanged',
  'projectsChanged',
  'workspaceTagsChanged',
  'workspaceActivityChanged',
  'runtimeSettingsChanged',
  'agentPresenceChanged',
};

class const WorkspaceListData({
  final List<WorkspaceSectionSummary> sections = const [],
  final bool supportsSections = false,
  final Object? source,
  required final List<WorkspaceSummary> workspaces,
  required final List<ProjectSummary> projects,
  required this.supportsMutations,
  final bool supportsPromptWorkspaceCreation = true,
  final bool supportsPromptImageUpload = false,
  final bool supportsPromptFileUpload = false,
  final bool supportsWorkspaceFiles = false,
  final bool supportsWorkspaceGitStatus = false,
  final bool supportsWorkspaceArchive = false,
  final bool supportsWorkspaceBranchSwitch = false,
  final bool supportsBranchRemoval = false,
  required final List<WorkspaceTagSummary> tags,
  required final Map<String, DateTime> activity,
  required final bool confirmWorkspaceRemoval,
  required final List<AgentPresenceSummary> agentPresence,
  final String? defaultAgentProfileId,
  final Map<String, int> terminalTabCountByWorkspaceId = const <String, int>{},
  final Set<MobileTerminalPinIdentity>? pinnedTerminalTabs,
}) {
  /// False against runtimes that predate the mobile mutation allowlist; the
  /// UI hides mutating actions in that case.
  final bool supportsMutations;

  WorkspaceSummary? workspaceById(String id) {
    for (final workspace in workspaces) {
      if (workspace.id == id) {
        return workspace;
      }
    }
    return null;
  }
}

@riverpod
class WorkspaceListController extends _$WorkspaceListController {
  @override
  Future<WorkspaceListData> build(String hostId) async {
    var active = true;
    final gate = MobileListRefreshGate(() {
      if (active && ref.mounted) ref.invalidateSelf();
    });
    ref.onDispose(() {
      active = false;
      gate.dispose();
    });
    final client = await ref.watch(workspaceClientProvider(hostId).future);
    final fullSidebar = client.supportsWorkspaceSidebarParity;
    if (active && ref.mounted) {
      final subscription = client.events.listen((event) {
        if (active && ref.mounted && _refreshEvents.contains(event.name)) {
          sidebarReloads.noted(hostId, event.name);
          gate.changed(
            coalesce: const {
              'agentPresenceChanged',
              'workspaceActivityChanged',
              'workspaceTabsChanged',
            }.contains(event.name),
          );
        }
      });
      ref.onDispose(subscription.cancel);
    }
    // Keep legacy Hosts usable with their original read-only listing methods.
    final WorkspaceSidebarSnapshot snapshot;
    final reasons = sidebarReloads.started(hostId);
    try {
      if (fullSidebar) {
        snapshot = await client.workspaceSidebarSnapshot();
      } else {
        final (projects, workspaces) = await (
          client.listProjects(),
          client.listWorkspaces(),
        ).wait;
        snapshot = WorkspaceSidebarSnapshot(
          projects: projects,
          workspaces: workspaces,
          tags: const <WorkspaceTagSummary>[],
          activity: const <String, DateTime>{},
          viewPrefs: const MobileViewPrefs(),
          confirmWorkspaceRemoval: true,
        );
      }
    } finally {
      gate.settled();
    }
    final tally = sidebarReloads.loaded(
      reasons,
      workspaces: snapshot.workspaces.length,
      agents: snapshot.agentPresence.length,
    );
    if (tally != null) Logger('SidebarReloads').info(tally);
    return WorkspaceListData(
      source: client,
      sections: snapshot.sections,
      supportsSections:
          fullSidebar &&
          client is MobileWorkspaceSectionClient &&
          (client as MobileWorkspaceSectionClient).supportsWorkspaceSections,
      workspaces: snapshot.workspaces,
      projects: snapshot.projects,
      supportsMutations: fullSidebar && client.supportsWorkspaceMutations,
      supportsPromptWorkspaceCreation:
          fullSidebar && client.supportsPromptWorkspaceCreation,
      supportsPromptImageUpload: client.supportsPromptImageUpload,
      // Sibling interface of MobileWorkspaceClient rather than a subtype: the
      // runtime client implements both, but neither promotes from the other.
      supportsPromptFileUpload:
          client is MobileCodexWorkspaceClient &&
          (client as MobileCodexWorkspaceClient).supportsPromptFileUpload,
      supportsWorkspaceFiles:
          client is MobileCodexWorkspaceClient &&
          (client as MobileCodexWorkspaceClient).supportsCodexWorkspaceFiles,
      supportsWorkspaceGitStatus:
          client is MobileCodexWorkspaceClient &&
          (client as MobileCodexWorkspaceClient).supportsWorkspaceGitStatus,
      supportsWorkspaceBranchSwitch:
          client is MobileWorkspaceBranchSwitchClient &&
          (client as MobileWorkspaceBranchSwitchClient)
              .supportsWorkspaceBranchSwitch,
      supportsBranchRemoval:
          client is MobileWorkspaceBranchRemovalClient &&
          (client as MobileWorkspaceBranchRemovalClient).supportsBranchRemoval,
      supportsWorkspaceArchive:
          client is MobileWorkspaceArchiveClient &&
          (client as MobileWorkspaceArchiveClient).supportsWorkspaceArchive,
      tags: snapshot.tags,
      activity: snapshot.activity,
      confirmWorkspaceRemoval: snapshot.confirmWorkspaceRemoval,
      agentPresence: snapshot.agentPresence,
      defaultAgentProfileId: snapshot.defaultAgentProfileId,
      terminalTabCountByWorkspaceId: snapshot.terminalTabCountByWorkspaceId,
      pinnedTerminalTabs: snapshot.pinnedTerminalTabs,
    );
  }

  Future<void> setSection(String workspaceId, String? sectionId) async {
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      await (client as MobileWorkspaceSectionClient).setWorkspaceSection(
        workspaceId,
        sectionId,
      );
      _invalidateIfMounted();
    } catch (error, stack) {
      Logger('WorkspaceListController')
          .warning('Could not set workspace section', error, stack);
      rethrow;
    }
  }

  Future<void> removeSection(String sectionId) async {
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      await (client as MobileWorkspaceSectionClient).removeWorkspaceSection(
        sectionId,
      );
      _invalidateIfMounted();
    } catch (error, stack) {
      Logger('WorkspaceListController')
          .warning('Could not delete workspace section', error, stack);
      rethrow;
    }
  }

  Future<void> setPinned(String workspaceId, bool isPinned) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    await client.setWorkspacePinned(workspaceId, isPinned);
    _invalidateIfMounted();
  }

  /// Pins or unpins [workspaceId] and every descendant of [workspaceId].
  /// Reloads once after the last mutation.
  Future<void> setTreePinned(String workspaceId, bool isPinned) async {
    final data = state.value;
    if (data == null) {
      return;
    }
    final targetIds = <String>[
      workspaceId,
      ...workspaceDescendantIds(data.workspaces, workspaceId),
    ];
    final client = await ref.read(workspaceClientProvider(hostId).future);
    for (final id in targetIds) {
      final workspace = data.workspaceById(id);
      if (workspace == null || workspace.isPinned == isPinned) {
        continue;
      }
      await client.setWorkspacePinned(id, isPinned);
    }
    _invalidateIfMounted();
  }

  Future<void> linkParent({
    required String childWorkspaceId,
    required String parentWorkspaceId,
  }) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    await client.linkWorkspaces(
      parentWorkspaceId: parentWorkspaceId,
      childWorkspaceId: childWorkspaceId,
    );
    _invalidateIfMounted();
  }

  Future<void> unlinkParent(WorkspaceSummary workspace) async {
    final parentId = workspace.parentWorkspaceId;
    if (parentId == null) {
      return;
    }
    final client = await ref.read(workspaceClientProvider(hostId).future);
    await client.unlinkWorkspaces(
      parentWorkspaceId: parentId,
      childWorkspaceId: workspace.id,
    );
    _invalidateIfMounted();
  }

  Future<WorkspaceCreationResult> createWorkspace({
    required String projectId,
    required String branch,
    String? sourceBranch,
    bool reuseExistingBranch = false,
    String? name,
    String? parentWorkspaceId,
  }) async {
    final keepAlive = ref.keepAlive();
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      final creation = await client.createManagedWorkspace(
        projectId: projectId,
        branch: branch,
        sourceBranch: sourceBranch,
        reuseExistingBranch: reuseExistingBranch,
        name: name,
      );
      var result = creation;
      if (creation.hasDeferredSetup) {
        final terminalClient = await ref.read(
          terminalClientProvider(hostId).future,
        );
        result = await launchDeferredWorkspaceSetup(terminalClient, creation);
      }
      final parentId = parentWorkspaceId?.trim();
      if (parentId != null && parentId.isNotEmpty) {
        try {
          await client.linkWorkspaces(
            parentWorkspaceId: parentId,
            childWorkspaceId: creation.workspace.id,
          );
        } on Object catch (error) {
          result = result.withParentLinkError(error);
        }
      }
      _invalidateIfMounted();
      return result;
    } finally {
      keepAlive.close();
    }
  }

  /// Removes the worktree. Its branch and commits stay without
  /// [branchRemoval].
  Future<void> deleteWorkspace(
    WorkspaceSummary workspace, {
    WorkspaceBranchRemoval? branchRemoval,
  }) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    if (branchRemoval != null) {
      if (client is! MobileWorkspaceBranchRemovalClient ||
          !(client as MobileWorkspaceBranchRemovalClient)
              .supportsBranchRemoval) {
        throw UnsupportedError('Update the Host to delete branches.');
      }
      await (client as MobileWorkspaceBranchRemovalClient)
          .removeManagedWorkspaceAndBranch(workspace.id, branchRemoval);
      _invalidateIfMounted();
      return;
    }
    await client.removeManagedWorkspace(
      workspace.id,
      deleteBranch: false,
      expectedCleanPath: workspace.path.isEmpty ? null : workspace.path,
    );
    _invalidateIfMounted();
  }

  Future<List<String>> cascadePreview(String workspaceId) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    return client.cascadePreview(workspaceId);
  }

  Future<void> renameWorkspace(String workspaceId, String name) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    await client.renameWorkspace(workspaceId, name);
    _invalidateIfMounted();
  }

  Future<WorkspaceSummary> switchWorkspaceBranch(
    WorkspaceSummary observed,
    String branch,
  ) async {
    final keepAlive = ref.keepAlive();
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (client is! MobileWorkspaceBranchSwitchClient ||
          !(client as MobileWorkspaceBranchSwitchClient)
              .supportsWorkspaceBranchSwitch) {
        throw UnsupportedError(
          'Update the Host for in-place branch switching.',
        );
      }
      return await (client as MobileWorkspaceBranchSwitchClient)
          .switchWorkspaceBranch(observed, branch);
    } finally {
      _invalidateIfMounted();
      keepAlive.close();
    }
  }

  Future<void> archiveWorkspace(WorkspaceSummary workspace) async {
    final keepAlive = ref.keepAlive();
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (client is! MobileWorkspaceArchiveClient ||
          !(client as MobileWorkspaceArchiveClient).supportsWorkspaceArchive) {
        throw UnsupportedError('Update the Host for workspace archive.');
      }
      final latest = (await client.listWorkspaces())
          .where((item) => item.id == workspace.id)
          .singleOrNull;
      if (latest == null ||
          latest.projectId != workspace.projectId ||
          latest.isMain ||
          latest.status != 'active') {
        throw StateError('Workspace is no longer eligible for archive.');
      }
      if (!latest.isArchived) {
        await (client as MobileWorkspaceArchiveClient).archiveWorkspace(
          workspace.id,
        );
      }
    } finally {
      _invalidateIfMounted();
      keepAlive.close();
    }
  }

  Future<WorkspaceSummary> restoreWorkspace(WorkspaceSummary workspace) async {
    final keepAlive = ref.keepAlive();
    try {
      final client = await ref.read(workspaceClientProvider(hostId).future);
      if (client is! MobileWorkspaceArchiveClient ||
          !(client as MobileWorkspaceArchiveClient).supportsWorkspaceArchive) {
        throw UnsupportedError('Update the Host for workspace restore.');
      }
      final latest = (await client.listWorkspaces())
          .where((item) => item.id == workspace.id)
          .singleOrNull;
      if (latest == null ||
          latest.projectId != workspace.projectId ||
          latest.status != 'active') {
        throw StateError('Workspace is no longer eligible for restore.');
      }
      if (!latest.isArchived) return latest;
      final restored = await (client as MobileWorkspaceArchiveClient)
          .restoreWorkspace(workspace.id);
      if (restored.id != workspace.id ||
          restored.projectId != workspace.projectId ||
          restored.isArchived) {
        throw StateError('Restored workspace identity changed.');
      }
      return restored;
    } finally {
      _invalidateIfMounted();
      keepAlive.close();
    }
  }

  Future<void> sleepWorkspace(String workspaceId) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    await client.sleepWorkspace(workspaceId);
    _invalidateIfMounted();
  }

  Future<String?> repositoryRemoteUrl(String workspaceId) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    return client.workspaceRepositoryRemoteUrl(workspaceId);
  }

  Future<WorkspaceTagSummary> createTag(String name, {String? color}) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    final tag = await client.createWorkspaceTag(name, color: color);
    _invalidateIfMounted();
    return tag;
  }

  Future<void> removeTag(String tagId) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    await client.removeWorkspaceTag(tagId);
    _invalidateIfMounted();
  }

  Future<void> setTags(String workspaceId, List<String> tagIds) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    await client.setWorkspaceTags(workspaceId, tagIds);
    _invalidateIfMounted();
  }

  void _invalidateIfMounted() {
    if (ref.mounted) {
      ref.invalidateSelf();
    }
  }
}
