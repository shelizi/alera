import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';

const mobileGitScopeReadCapability = 'mobileWorkspaceGitScopeReadV1';
const maxScopedGitStatusItems = 200;
const maxScopedGitPatchBytes = 512 * 1024 * 3;

bool validNestedGitPath(String path) =>
    path.isNotEmpty &&
    utf8.encode(path).length <= 4096 &&
    !path.contains('\uFFFD') &&
    validWorkspaceDirectoryPlace(path);

bool canInspectNestedGitRoot(MobileWorkspaceDirectoryEntry entry) =>
    entry.isDirectory &&
    validNestedGitPath(entry.relativePath) &&
    entry.relativePath.split('/').last == entry.name;

class MobileNestedGitScope {
  const MobileNestedGitScope._(
    this.workspaceId,
    this.gitRoot,
    this.branch,
    this.detachedHead,
    this.items,
    this.truncated,
  );
  final String workspaceId;
  final String gitRoot;
  final String? branch;
  final bool detachedHead;
  final List<MobileWorkspaceGitStatusEntry> items;
  final bool truncated;

  factory MobileNestedGitScope.parse(
    Map<String, Object?> raw,
    String workspaceId,
    String gitRoot,
  ) {
    final items = raw['items'];
    final branch = raw['branch'];
    if (!validNestedGitPath(gitRoot) ||
        raw['workspaceId'] != workspaceId ||
        raw['gitRoot'] != gitRoot ||
        raw['detachedHead'] is! bool ||
        raw['truncated'] is! bool ||
        raw['checkoutSupported'] != false ||
        (branch != null &&
            (branch is! String ||
                branch.isEmpty ||
                utf8.encode(branch).length > 1024 ||
                branch.runes.any(
                  (rune) => rune < 32 || (rune >= 127 && rune <= 159),
                ))) ||
        items is! List ||
        items.length > maxScopedGitStatusItems) {
      throw const FormatException('Nested Git scope differs');
    }
    final parsed = <MobileWorkspaceGitStatusEntry>[];
    final seen = <String>{};
    for (final item in items) {
      if (item is! Map ||
          item['relativePath'] is! String ||
          !validNestedGitPath(item['relativePath'] as String) ||
          !seen.add(item['relativePath'] as String) ||
          !const {
            'conflict',
            'deleted',
            'added',
            'renamed',
            'modified',
          }.contains(item['status']) ||
          item['staged'] is! bool ||
          item['unstaged'] is! bool ||
          item['untracked'] is! bool ||
          (item['staged'] != true && item['unstaged'] != true) ||
          (item['untracked'] == true && item['unstaged'] != true)) {
        throw const FormatException('Invalid scoped Git change');
      }
      parsed.add(
        MobileWorkspaceGitStatusEntry(
          relativePath: item['relativePath'] as String,
          status: item['status'] as String,
          staged: item['staged'] as bool,
          unstaged: item['unstaged'] as bool,
          untracked: item['untracked'] as bool,
        ),
      );
    }
    return MobileNestedGitScope._(
      workspaceId,
      gitRoot,
      branch as String?,
      raw['detachedHead'] as bool,
      List.unmodifiable(parsed),
      raw['truncated'] as bool,
    );
  }

  List<MobileWorkspaceGitStatusEntry> changes(MobileGitDiffArea area) => items
      .where(
        (item) => switch (area) {
          MobileGitDiffArea.staged => item.staged,
          MobileGitDiffArea.unstaged => item.unstaged && !item.untracked,
          MobileGitDiffArea.untracked => item.untracked,
        },
      )
      .toList(growable: false);
}

MobileWorkspaceFileDiff parseNestedGitPatch(
  Map<String, Object?> raw,
  MobileNestedGitScope scope,
  String path,
  MobileGitDiffArea area,
) {
  final patch = raw['patch'];
  if (!validNestedGitPath(path) ||
      !scope.changes(area).any((item) => item.relativePath == path) ||
      raw['workspaceId'] != scope.workspaceId ||
      raw['gitRoot'] != scope.gitRoot ||
      raw['relativePath'] != path ||
      raw['area'] != area.name ||
      raw['fullContext'] != false ||
      raw['truncated'] is! bool ||
      patch is! String ||
      utf8.encode(patch).length > maxScopedGitPatchBytes) {
    throw const FormatException('Scoped Git patch differs');
  }
  return MobileWorkspaceFileDiff(
    relativePath: path,
    patch: patch,
    truncated: raw['truncated'] as bool,
    area: area.name,
  );
}
