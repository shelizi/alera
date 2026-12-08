import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';

const mobileGitScopeReadCapability = 'mobileWorkspaceGitScopeReadV1';
const mobileGitScopeWriteCapability = 'mobileWorkspaceGitScopeWriteV1';
const maxNestedGitStagePaths = 50;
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

bool _nestedGitToken(Object? raw) =>
    raw is String && RegExp(r'^[0-9a-f]{64}$').hasMatch(raw);
bool _nestedGitOid(Object? raw) =>
    raw is String && RegExp(r'^[0-9a-f]{40}$').hasMatch(raw);
bool _nestedGitBranch(Object? raw) =>
    raw is String &&
    raw.isNotEmpty &&
    utf8.encode(raw).length <= 1024 &&
    !raw.runes.any((rune) => rune < 32 || (rune >= 127 && rune <= 159));

bool _matchesNestedScope(
  Map<String, Object?> raw,
  MobileNestedGitScope scope,
) => raw['workspaceId'] == scope.workspaceId && raw['gitRoot'] == scope.gitRoot;

bool canStageNestedGitChange(MobileWorkspaceGitStatusEntry entry, bool stage) =>
    validNestedGitPath(entry.relativePath) &&
    entry.status != 'conflict' &&
    entry.status != 'renamed' &&
    (stage ? entry.unstaged : entry.staged);

bool validNestedGitStageSelection(
  MobileNestedGitScope scope,
  List<String> paths,
  bool stage,
) =>
    !scope.detachedHead &&
    scope.branch != null &&
    paths.isNotEmpty &&
    paths.length <= maxNestedGitStagePaths &&
    paths.toSet().length == paths.length &&
    paths.every(
      (path) => scope.items.any(
        (item) =>
            item.relativePath == path && canStageNestedGitChange(item, stage),
      ),
    );

bool _samePaths(Object? raw, List<String> expected) =>
    raw is List &&
    raw.length == expected.length &&
    List.generate(
      expected.length,
      (i) => raw[i] == expected[i],
    ).every((match) => match);

class MobileNestedGitStageReview {
  const MobileNestedGitStageReview._(
    this.scope,
    this.paths,
    this.stage,
    this.branch,
    this.headOid,
    this.reviewToken,
  );
  final MobileNestedGitScope scope;
  final List<String> paths;
  final bool stage;
  final String branch;
  final String headOid;
  final String reviewToken;
  factory MobileNestedGitStageReview.parse(
    Map<String, Object?> raw,
    MobileNestedGitScope scope,
    List<String> paths,
    bool stage,
  ) {
    if (!validNestedGitStageSelection(scope, paths, stage) ||
        !_matchesNestedScope(raw, scope) ||
        !_samePaths(raw['relativePaths'], paths) ||
        raw['stage'] != stage ||
        raw['applied'] != false ||
        raw['branch'] != scope.branch ||
        !_nestedGitBranch(raw['branch']) ||
        !_nestedGitOid(raw['headOid']) ||
        !_nestedGitToken(raw['reviewToken'])) {
      throw const FormatException('Nested Git stage review differs');
    }
    return MobileNestedGitStageReview._(
      scope,
      List.unmodifiable(paths),
      stage,
      raw['branch'] as String,
      raw['headOid'] as String,
      raw['reviewToken'] as String,
    );
  }
  void verifyApplied(Map<String, Object?> raw) {
    if (!_matchesNestedScope(raw, scope) ||
        !_samePaths(raw['relativePaths'], paths) ||
        raw['stage'] != stage ||
        raw['applied'] != true ||
        raw['branch'] != branch ||
        raw['headOid'] != headOid ||
        raw['reviewToken'] != reviewToken) {
      throw const FormatException('Nested Git staging receipt differs');
    }
  }
}

class MobileNestedGitCommitPreview {
  const MobileNestedGitCommitPreview._(
    this.scope,
    this.branch,
    this.headOid,
    this.indexTreeOid,
    this.paths,
    this.reviewToken,
  );
  final MobileNestedGitScope scope;
  final String branch;
  final String headOid;
  final String indexTreeOid;
  final List<String> paths;
  final String reviewToken;
  factory MobileNestedGitCommitPreview.parse(
    Map<String, Object?> raw,
    MobileNestedGitScope scope,
  ) {
    final paths = raw['paths'];
    if (!_matchesNestedScope(raw, scope) ||
        scope.detachedHead ||
        raw['branch'] != scope.branch ||
        !_nestedGitBranch(raw['branch']) ||
        !_nestedGitOid(raw['headOid']) ||
        !_nestedGitOid(raw['indexTreeOid']) ||
        !_nestedGitToken(raw['reviewToken']) ||
        paths is! List ||
        paths.length > maxScopedGitStatusItems ||
        raw['stagedFiles'] != paths.length ||
        paths.any((path) => path is! String || !validNestedGitPath(path)) ||
        paths.toSet().length != paths.length) {
      throw const FormatException('Nested Git commit preview differs');
    }
    return MobileNestedGitCommitPreview._(
      scope,
      raw['branch'] as String,
      raw['headOid'] as String,
      raw['indexTreeOid'] as String,
      List.unmodifiable(paths.cast<String>()),
      raw['reviewToken'] as String,
    );
  }
  MobileWorkspaceFileDiff parsePatch(Map<String, Object?> raw, String path) {
    final patch = raw['patch'];
    if (!paths.contains(path) ||
        !_matchesNestedScope(raw, scope) ||
        raw['reviewToken'] != reviewToken ||
        raw['relativePath'] != path ||
        raw['area'] != 'staged' ||
        raw['fullContext'] != false ||
        raw['truncated'] is! bool ||
        patch is! String ||
        utf8.encode(patch).length > maxScopedGitPatchBytes) {
      throw const FormatException('Nested reviewed commit patch differs');
    }
    return MobileWorkspaceFileDiff(
      relativePath: path,
      patch: patch,
      truncated: raw['truncated'] as bool,
      area: 'staged',
    );
  }

  String verifyCommit(Map<String, Object?> raw) {
    if (!_matchesNestedScope(raw, scope) ||
        raw['reviewToken'] != reviewToken ||
        raw['branch'] != branch ||
        raw['parentOid'] != headOid ||
        raw['indexTreeOid'] != indexTreeOid ||
        raw['applied'] != true ||
        !_nestedGitOid(raw['commitOid']) ||
        raw['commitOid'] == headOid) {
      throw const FormatException('Nested Git commit receipt differs');
    }
    return raw['commitOid'] as String;
  }
}
