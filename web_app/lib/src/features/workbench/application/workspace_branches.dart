import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/keep_unused.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branch_actions.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_branches.g.dart';

/// Everything about the branches of a workspace. In a repository with many
/// branches this takes the Host seconds, because it compares each of them with
/// the current one.
@Riverpod(retry: neverRetry)
Future<MobileLocalBranchCatalog> branchCatalog(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  ref.keepUnused();
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return WorkspaceBranchActions(
    client: client,
    workspaceId: workspaceId,
  ).load();
}

/// The names of all branches. They come with any page of the history, long
/// before the [branchCatalog].
@Riverpod(retry: neverRetry)
Future<MobileWorkspaceGitHistory> branchNames(
  Ref ref,
  String runtimeId,
  String workspaceId,
) async {
  ref.keepUnused();
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.loadWorkspaceGitHistoryPage(workspaceId, scope: .all, limit: 1);
}

/// Null when the Host does not share favorites.
@Riverpod(retry: neverRetry)
Future<MobileProjectBranchFavorites?> branchFavorites(
  Ref ref,
  String runtimeId,
  String projectId,
) async {
  ref.keepUnused();
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  if (!client.supportsProjectGitFavorites || !ref.mounted) return null;
  // Another app or an Agent can change them while they are shown.
  final changes = client.events.listen((event) {
    if (event.name == 'gitFavoritesChanged') ref.invalidateSelf();
  });
  ref.onDispose(() => unawaited(changes.cancel()));
  return client.loadProjectGitFavorites(projectId);
}

/// The branches a new workspace of a project can start from. Those of a
/// [workspaceId] in the project are the same, and the Host finds them sooner.
@Riverpod(retry: neverRetry)
Future<ProjectBranches> projectBranches(
  Ref ref,
  String runtimeId,
  String projectId, {
  required String? workspaceId,
}) async {
  if (workspaceId != null) {
    try {
      final names = await ref.watch(
        branchNamesProvider(runtimeId, workspaceId).future,
      );
      List<String> named(Iterable<MobileWorkspaceGitRef> refs) => [
        for (final branch in refs)
          if (!branch.name.endsWith('/HEAD')) branch.name,
      ]..sort();
      return ProjectBranches(
        projectId: projectId,
        branches: named(names.refs),
        localBranches: named(names.refs.where((branch) => !branch.remote)),
      );
    } on Object {
      // The project itself can still be readable.
    }
  }
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  return client.listBranches(projectId);
}

/// Reads all of them again, after a change or when the list is opened.
void refreshBranches(void Function(ProviderOrFamily) invalidate) {
  invalidate(branchCatalogProvider);
  invalidate(branchNamesProvider);
  invalidate(branchFavoritesProvider);
}

/// The branches of a workspace as far as they are known, with the shared
/// favorites. These are null when the Host does not share them.
class const BranchListing({
  required final String? current,
  required final List<MobileLocalBranch> local,
  required final List<MobileLocalBranch> remote,

  /// Null while only the names are known. That is enough to look for a branch
  /// and to switch to it.
  final MobileLocalBranchCatalog? catalog,
  final MobileProjectBranchFavorites? favorites,
}) {
  /// Null when nothing is known yet. [workspaces] are those of the project.
  static BranchListing? merge({
    required MobileWorkspaceGitHistory? names,
    required MobileLocalBranchCatalog? catalog,
    required Iterable<WorkspaceSummary> workspaces,
    MobileProjectBranchFavorites? favorites,
  }) {
    if (names == null && catalog == null) return null;
    final open = {
      for (final workspace in workspaces)
        if (workspace.branch case final branch? when !workspace.isArchived)
          branch: workspace,
    };
    List<MobileLocalBranch> rows({required bool remote}) {
      final known =
          (remote ? catalog?.remoteItems : catalog?.items) ??
          const <MobileLocalBranch>[];
      // A complete catalog is newer than the names.
      final partial =
          catalog == null ||
          (remote ? catalog.remoteTruncated : catalog.truncated);
      if (!partial || names == null) return known;
      final seen = {for (final branch in known) branch.name};
      return [
        ...known,
        for (final ref in names.refs)
          if (ref.remote == remote &&
              !ref.name.endsWith('/HEAD') &&
              seen.add(ref.name))
            MobileLocalBranch(
              name: ref.name,
              oid: ref.commitId,
              // Unknown, so nothing may be done that depends on it.
              protected: true,
              merged: false,
              remote: remote,
              workspaceId: remote ? null : open[ref.name]?.id,
              workspaceName: remote ? null : open[ref.name]?.name,
            ),
      ]..sort((a, b) => a.name.compareTo(b.name));
    }

    return BranchListing(
      current: catalog?.branch ?? names?.branch,
      local: rows(remote: false),
      remote: rows(remote: true),
      catalog: catalog,
      favorites: favorites,
    );
  }

  MobileLocalBranch? find(String? name) =>
      local.where((branch) => branch.name == name).firstOrNull;
}
