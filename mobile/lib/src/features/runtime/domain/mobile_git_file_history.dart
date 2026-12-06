import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

const mobileWorkspaceGitFileHistoryCapability =
    'mobileWorkspaceGitFileHistoryV1';

bool isMobileGitFileHistoryPath(String path) =>
    path.isNotEmpty &&
    utf8.encode(path).length <= 4096 &&
    !RegExp(r'[\\:\x00-\x1f\x7f-\x9f]').hasMatch(path) &&
    path
        .split('/')
        .every(
          (part) =>
              part.isNotEmpty &&
              part != '.' &&
              part != '..' &&
              !const {'.git', '.hg', '.svn'}.contains(part.toLowerCase()),
        );

class MobileGitFileHistoryEntry {
  const MobileGitFileHistoryEntry(this.commit, this.changesAgainst);

  factory MobileGitFileHistoryEntry.fromJson(Map<String, Object?> json) {
    final commit = MobileWorkspaceGitCommit.fromJson(json);
    final raw = json['changesAgainst'];
    final parents = json['parents'];
    final oid = MobileGitCommitPreview.validOid;
    if (!oid(commit.id) ||
        parents is! List ||
        parents.length != commit.parents.length ||
        commit.parents.length > 64 ||
        commit.parents.any((id) => !oid(id)) ||
        commit.parents.toSet().length != commit.parents.length ||
        raw is! List ||
        raw.isEmpty ||
        raw.length > 64) {
      throw const FormatException('Invalid file history commit.');
    }
    final changes = <String?>[];
    for (final item in raw) {
      if (item == null && commit.parents.isEmpty) {
        changes.add(null);
      } else if (item is String && commit.parents.contains(item)) {
        changes.add(item);
      } else {
        throw const FormatException('Invalid file history comparison parent.');
      }
    }
    if (changes.toSet().length != changes.length) {
      throw const FormatException('Duplicate file history parent.');
    }
    return MobileGitFileHistoryEntry(commit, List.unmodifiable(changes));
  }

  final MobileWorkspaceGitCommit commit;

  /// Only real parents against which the exact path changed; null for a root.
  final List<String?> changesAgainst;
}

class MobileGitFileHistoryPage {
  const MobileGitFileHistoryPage({
    required this.workspaceId,
    required this.instanceId,
    required this.relativePath,
    required this.commits,
    this.nextCursor,
    this.limitReason,
  });

  factory MobileGitFileHistoryPage.fromJson(
    Map<String, Object?> json, {
    required String workspaceId,
    required String relativePath,
    required int limit,
    MobileGitHistoryCursor? cursor,
  }) {
    final instance = json.requiredString('instanceId');
    final raw = json['commits'];
    final reason = json['limitReason'];
    final offset = cursor?.offset ?? 0;
    if (json['scope'] != 'allBranches' ||
        json['workspaceId'] != workspaceId ||
        json['relativePath'] != relativePath ||
        instance.isEmpty ||
        !isMobileGitFileHistoryPath(relativePath) ||
        raw is! List ||
        raw.length > limit ||
        offset + raw.length > 1000 ||
        (offset > 0 && raw.isEmpty) ||
        (reason != null && reason != 'scan' && reason != 'matches')) {
      throw const FormatException('Invalid file history scope or page.');
    }
    final rows = <MobileGitFileHistoryEntry>[
      for (final item in raw)
        MobileGitFileHistoryEntry.fromJson(asJsonMap(item)),
    ];
    final next = json['nextCursor'] == null
        ? null
        : MobileGitHistoryCursor.fromJson(asJsonMap(json['nextCursor']));
    if (rows.map((entry) => entry.commit.id).toSet().length != rows.length ||
        (next != null &&
            (reason != null ||
                rows.isEmpty ||
                next.offset != offset + rows.length)) ||
        (reason == 'matches' && offset + rows.length != 1000)) {
      throw const FormatException('Inconsistent file history pagination.');
    }
    return MobileGitFileHistoryPage(
      workspaceId: workspaceId,
      instanceId: instance,
      relativePath: relativePath,
      commits: List.unmodifiable(rows),
      nextCursor: next,
      limitReason: reason as String?,
    );
  }

  final String workspaceId;
  final String instanceId;
  final String relativePath;
  final List<MobileGitFileHistoryEntry> commits;
  final MobileGitHistoryCursor? nextCursor;
  final String? limitReason;

  MobileGitFileHistoryPage append(MobileGitFileHistoryPage page) {
    if (nextCursor?.offset != commits.length ||
        page.workspaceId != workspaceId ||
        page.instanceId != instanceId ||
        page.relativePath != relativePath ||
        page.commits.isEmpty) {
      throw StateError('File history changed. Refresh before loading more.');
    }
    final combined = [...commits, ...page.commits];
    if (combined.length > 1000 ||
        combined.map((entry) => entry.commit.id).toSet().length !=
            combined.length ||
        (page.nextCursor != null &&
            page.nextCursor!.offset != combined.length)) {
      throw StateError('Inconsistent file history page.');
    }
    return MobileGitFileHistoryPage(
      workspaceId: workspaceId,
      instanceId: instanceId,
      relativePath: relativePath,
      commits: List.unmodifiable(combined),
      nextCursor: page.nextCursor,
      limitReason: page.limitReason,
    );
  }
}

/// Optional read-only surface, so older paired Hosts never interpret an
/// unknown single-file request as repository-wide history.
abstract interface class MobileWorkspaceGitFileHistoryClient {
  bool get supportsWorkspaceGitFileHistory;
  Future<MobileGitFileHistoryPage> loadWorkspaceGitFileHistory(
    String workspaceId, {
    required String relativePath,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  });
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitFileHistoryPatch({
    required String workspaceId,
    required String relativePath,
    required String? baseCommit,
    required String targetCommit,
  });
}
