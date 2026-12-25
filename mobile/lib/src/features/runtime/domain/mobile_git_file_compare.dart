import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_file_history.dart';

const mobileWorkspaceGitFileCompareCapability =
    'mobileWorkspaceGitFileCompareV1';
const mobileWorkspaceGitFileLatestCapability = 'mobileWorkspaceGitFileLatestV1';
const _maxBranches = 4096;
const _maxFileBytes = 512 * 1024;

class MobileGitFileCompareBranch {
  const MobileGitFileCompareBranch({
    required this.name,
    required this.remote,
    required this.commitId,
  });
  final String name;
  final bool remote;
  final String commitId;

  factory MobileGitFileCompareBranch.fromJson(Map<String, Object?> json) {
    final name = json.requiredString('name');
    final id = json.requiredString('commitId');
    if (name.isEmpty ||
        utf8.encode(name).length > 1024 ||
        RegExp(r'[\x00-\x1f\x7f-\x9f]').hasMatch(name) ||
        json['remote'] is! bool ||
        !MobileGitCommitPreview.validOid(id)) {
      throw const FormatException('Invalid file comparison branch.');
    }
    return MobileGitFileCompareBranch(
      name: name,
      remote: json['remote'] as bool,
      commitId: id,
    );
  }

  Map<String, Object?> toJson() => {
    'name': name,
    'remote': remote,
    'commitId': commitId,
  };
  bool matches(MobileGitFileCompareBranch other) =>
      name == other.name &&
      remote == other.remote &&
      commitId == other.commitId;
}

class MobileGitFileCompareCatalog {
  const MobileGitFileCompareCatalog({
    required this.workspaceId,
    required this.instanceId,
    required this.relativePath,
    required this.branches,
    this.currentBranch,
  });
  final String workspaceId;
  final String instanceId;
  final String relativePath;
  final List<MobileGitFileCompareBranch> branches;
  final String? currentBranch;

  factory MobileGitFileCompareCatalog.fromJson(
    Map<String, Object?> json, {
    required String workspaceId,
    required String relativePath,
  }) {
    final instance = json.requiredString('instanceId');
    final raw = json['branches'];
    final current = json['currentBranch'];
    if (json['mode'] != 'branches' ||
        json['workspaceId'] != workspaceId ||
        json['relativePath'] != relativePath ||
        instance.isEmpty ||
        !isMobileGitFileHistoryPath(relativePath) ||
        raw is! List ||
        raw.length > _maxBranches ||
        (current != null && current is! String)) {
      throw const FormatException('Invalid file comparison catalog.');
    }
    final branches = [
      for (final item in raw)
        MobileGitFileCompareBranch.fromJson(asJsonMap(item)),
    ];
    if (branches.map((b) => (b.remote, b.name)).toSet().length !=
        branches.length) {
      throw const FormatException('Inconsistent branch catalog.');
    }
    return MobileGitFileCompareCatalog(
      workspaceId: workspaceId,
      instanceId: instance,
      relativePath: relativePath,
      branches: List.unmodifiable(branches),
      currentBranch: current as String?,
    );
  }

  bool contains(MobileGitFileCompareBranch branch) =>
      branches.any((b) => b.matches(branch));
}

enum MobileGitFileCompareStatus {
  identical('No content changes'),
  modified('Modified in working file'),
  added('Added in working file'),
  deleted('Deleted from working directory'),
  absent('File absent in both versions');

  MobileGitFileCompareStatus(this.label);
  final String label;
}

class MobileGitFileDiffContent {
  const MobileGitFileDiffContent({
    required this.status,
    required this.patch,
    required this.truncated,
    required this.fullContext,
    required this.branchBytes,
    required this.worktreeBytes,
    required this.worktreeSha256,
  });
  final MobileGitFileCompareStatus status;
  final String patch;
  final bool truncated;
  final bool fullContext;
  final int? branchBytes;
  final int? worktreeBytes;
  final String? worktreeSha256;

  factory MobileGitFileDiffContent.fromJson(
    Map<String, Object?> json, {
    required bool fullContext,
  }) {
    final status = MobileGitFileCompareStatus.values.byName(
      json.requiredString('status'),
    );
    final patch = json['patch'];
    final before = json['branchBytes'];
    final after = json['worktreeBytes'];
    final sha = json['worktreeSha256'];
    bool validSize(Object? value) =>
        value == null || (value is int && value >= 0 && value <= _maxFileBytes);
    final exists = switch (status) {
      MobileGitFileCompareStatus.identical ||
      MobileGitFileCompareStatus.modified => (true, true),
      MobileGitFileCompareStatus.added => (false, true),
      MobileGitFileCompareStatus.deleted => (true, false),
      MobileGitFileCompareStatus.absent => (false, false),
    };
    if (json['fullContext'] != fullContext ||
        json['truncated'] is! bool ||
        patch is! String ||
        utf8.encode(patch).length > _maxFileBytes + 3 ||
        !validSize(before) ||
        !validSize(after) ||
        json['branchFileExists'] != exists.$1 ||
        json['worktreeFileExists'] != exists.$2 ||
        (before != null) != exists.$1 ||
        (after != null) != exists.$2 ||
        (exists.$2
            ? sha is! String || !RegExp(r'^[0-9a-f]{64}$').hasMatch(sha)
            : sha != null) ||
        (status == MobileGitFileCompareStatus.identical && before != after) ||
        ((status == MobileGitFileCompareStatus.identical ||
                status == MobileGitFileCompareStatus.absent) &&
            (patch.isNotEmpty || json['truncated'] == true))) {
      throw const FormatException('File comparison receipt changed.');
    }
    return MobileGitFileDiffContent(
      status: status,
      patch: patch,
      truncated: json['truncated'] as bool,
      fullContext: fullContext,
      branchBytes: before as int?,
      worktreeBytes: after as int?,
      worktreeSha256: sha as String?,
    );
  }
}

class MobileGitFileComparison {
  const MobileGitFileComparison({
    required this.catalog,
    required this.branch,
    required this.status,
    required this.patch,
    required this.truncated,
    required this.fullContext,
    required this.branchBytes,
    required this.worktreeBytes,
    required this.worktreeSha256,
  });
  final MobileGitFileCompareCatalog catalog;
  final MobileGitFileCompareBranch branch;
  final MobileGitFileCompareStatus status;
  final String patch;
  final bool truncated;
  final bool fullContext;
  final int? branchBytes;
  final int? worktreeBytes;
  final String? worktreeSha256;

  factory MobileGitFileComparison.fromJson(
    Map<String, Object?> json, {
    required MobileGitFileCompareCatalog catalog,
    required MobileGitFileCompareBranch branch,
    required bool fullContext,
  }) {
    final returned = MobileGitFileCompareBranch.fromJson(
      asJsonMap(json['branch']),
    );
    if (!catalog.contains(branch) ||
        !returned.matches(branch) ||
        json['mode'] != 'compare' ||
        json['workspaceId'] != catalog.workspaceId ||
        json['instanceId'] != catalog.instanceId ||
        json['relativePath'] != catalog.relativePath) {
      throw const FormatException('File comparison receipt changed.');
    }
    final diff = MobileGitFileDiffContent.fromJson(
      json,
      fullContext: fullContext,
    );
    return MobileGitFileComparison(
      catalog: catalog,
      branch: branch,
      status: diff.status,
      patch: diff.patch,
      truncated: diff.truncated,
      fullContext: diff.fullContext,
      branchBytes: diff.branchBytes,
      worktreeBytes: diff.worktreeBytes,
      worktreeSha256: diff.worktreeSha256,
    );
  }
}

class MobileGitFileLatestComparison {
  const MobileGitFileLatestComparison({
    required this.workspaceId,
    required this.instanceId,
    required this.relativePath,
    required this.headOid,
    required this.revisionOid,
    required this.revisionSubject,
    required this.diff,
  });

  factory MobileGitFileLatestComparison.fromJson(
    Map<String, Object?> json, {
    required String workspaceId,
    required String relativePath,
    required bool fullContext,
    MobileGitFileLatestComparison? expected,
  }) {
    final instance = json.requiredString('instanceId');
    final head = json.requiredString('headOid');
    final revision = json.requiredString('revisionOid');
    final subject = json['revisionSubject'];
    if (json['mode'] != 'latest' ||
        json['workspaceId'] != workspaceId ||
        json['relativePath'] != relativePath ||
        !isMobileGitFileHistoryPath(relativePath) ||
        instance.isEmpty ||
        !MobileGitCommitPreview.validOid(head) ||
        !MobileGitCommitPreview.validOid(revision) ||
        head == '0' * 40 ||
        revision == '0' * 40 ||
        subject is! String ||
        subject.runes.length > 240 ||
        json['branch'] != null ||
        json['branchFileExists'] != true ||
        (expected != null &&
            (expected.workspaceId != workspaceId ||
                expected.instanceId != instance ||
                expected.relativePath != relativePath ||
                expected.headOid != head ||
                expected.revisionOid != revision))) {
      throw const FormatException('Latest file revision identity changed.');
    }
    return MobileGitFileLatestComparison(
      workspaceId: workspaceId,
      instanceId: instance,
      relativePath: relativePath,
      headOid: head,
      revisionOid: revision,
      revisionSubject: subject,
      diff: MobileGitFileDiffContent.fromJson(json, fullContext: fullContext),
    );
  }

  final String workspaceId;
  final String instanceId;
  final String relativePath;
  final String headOid;
  final String revisionOid;
  final String revisionSubject;
  final MobileGitFileDiffContent diff;
}

abstract interface class MobileWorkspaceGitFileLatestClient {
  bool get supportsWorkspaceGitFileLatest;
  Future<MobileGitFileLatestComparison> compareWorkspaceGitFileLatest(
    String workspaceId, {
    required String relativePath,
    bool fullContext = false,
    MobileGitFileLatestComparison? expected,
  });
}

abstract interface class MobileWorkspaceGitFileCompareClient {
  bool get supportsWorkspaceGitFileCompare;
  Future<MobileGitFileCompareCatalog> loadWorkspaceGitFileCompareBranches(
    String workspaceId, {
    required String relativePath,
  });
  Future<MobileGitFileComparison> compareWorkspaceGitFile(
    MobileGitFileCompareCatalog catalog,
    MobileGitFileCompareBranch branch, {
    bool fullContext = false,
  });
}
