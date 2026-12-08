import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_scope.dart';

const mobileGitScopeHistoryCapability = 'mobileWorkspaceGitScopeHistoryV1';
const nestedHistoryPageSize = 40;
const nestedHistoryLimit = 2000;
const nestedRevisionFileLimit = 200;

bool _oid(Object? value) =>
    value is String && RegExp(r'^[0-9a-f]{40}$').hasMatch(value);
bool _token(Object? value) =>
    value is String && RegExp(r'^[0-9a-f]{64}$').hasMatch(value);

Map<String, Object?> nestedHistoryAnchor(
  MobileNestedGitScope scope,
  String? token,
) {
  final head = scope.localBranches?.headOid;
  if (!validNestedGitPath(scope.gitRoot) ||
      !_oid(head) ||
      (token != null && !_token(token))) {
    throw ArgumentError('Nested Git history is unavailable.');
  }
  return {
    'workspaceId': scope.workspaceId,
    'gitRoot': scope.gitRoot,
    'expectedBranch': scope.branch,
    'expectedHeadOid': head,
    'scopeToken': token,
  };
}

bool _same(Map<String, Object?> raw, Map<String, Object?> expected) =>
    expected.entries.every(
      (entry) => raw.containsKey(entry.key) && raw[entry.key] == entry.value,
    );

class MobileNestedGitCommit {
  const MobileNestedGitCommit._(
    this.oid,
    this.summary,
    this.author,
    this.time,
    this.parentCount,
    this.firstParent,
  );
  final String oid;
  final String summary;
  final String author;
  final int time;
  final int parentCount;
  final String? firstParent;

  factory MobileNestedGitCommit.parse(Object? raw) {
    if (raw is! Map ||
        !_oid(raw['oid']) ||
        raw['summary'] is! String ||
        utf8.encode(raw['summary'] as String).length > 1200 ||
        raw['author'] is! String ||
        utf8.encode(raw['author'] as String).length > 400 ||
        raw['time'] is! int ||
        (raw['time'] as int).abs() > 8640000000000 ||
        raw['parentCount'] is! int ||
        (raw['parentCount'] as int) < 0 ||
        (raw['parentCount'] == 0
            ? raw['firstParent'] != null
            : !_oid(raw['firstParent'])) ||
        raw['firstParent'] == raw['oid']) {
      throw const FormatException('Invalid nested commit.');
    }
    return MobileNestedGitCommit._(
      raw['oid'] as String,
      raw['summary'] as String,
      raw['author'] as String,
      raw['time'] as int,
      raw['parentCount'] as int,
      raw['firstParent'] as String?,
    );
  }
}

class MobileNestedGitHistoryPage {
  const MobileNestedGitHistoryPage._(
    this.scope,
    this.scopeToken,
    this.offset,
    this.items,
    this.nextOffset,
    this.truncated,
  );
  final MobileNestedGitScope scope;
  final String scopeToken;
  final int offset;
  final List<MobileNestedGitCommit> items;
  final int? nextOffset;
  final bool truncated;

  static Map<String, Object?> request(
    MobileNestedGitScope scope,
    int offset,
    String? token,
  ) {
    if (offset < 0 ||
        offset >= nestedHistoryLimit ||
        offset % nestedHistoryPageSize != 0 ||
        (offset != 0 && token == null)) {
      throw ArgumentError('Invalid nested history page.');
    }
    return {...nestedHistoryAnchor(scope, token), 'offset': offset};
  }

  factory MobileNestedGitHistoryPage.parse(
    Map<String, Object?> raw,
    MobileNestedGitScope scope,
    int offset,
    String? token,
  ) {
    final expected = request(scope, offset, token)..remove('scopeToken');
    final rows = raw['items'];
    final next = raw['nextOffset'];
    if (!_same(raw, expected) ||
        !_token(raw['scopeToken']) ||
        (token != null && raw['scopeToken'] != token) ||
        raw['truncated'] is! bool ||
        rows is! List ||
        rows.isEmpty ||
        rows.length > nestedHistoryPageSize ||
        (next != null &&
            (next != offset + nestedHistoryPageSize ||
                rows.length != nestedHistoryPageSize ||
                (next as int) >= nestedHistoryLimit ||
                raw['truncated'] == true)) ||
        (raw['truncated'] == true &&
            offset + rows.length != nestedHistoryLimit)) {
      throw const FormatException('Nested history response differs.');
    }
    final commits = rows
        .map(MobileNestedGitCommit.parse)
        .toList(growable: false);
    if (commits.map((item) => item.oid).toSet().length != commits.length ||
        (offset == 0 && commits.first.oid != scope.localBranches!.headOid)) {
      throw const FormatException('Nested history commits differ.');
    }
    return MobileNestedGitHistoryPage._(
      scope,
      raw['scopeToken'] as String,
      offset,
      List.unmodifiable(commits),
      next as int?,
      raw['truncated'] as bool,
    );
  }
}

class MobileNestedGitRevisionSelection {
  const MobileNestedGitRevisionSelection._(
    this.page,
    this.kind,
    this.baseCommit,
    this.targetCommit,
    this.targetBranch,
  );
  final MobileNestedGitHistoryPage page;
  final String kind;
  final String? baseCommit;
  final String targetCommit;
  final String? targetBranch;

  factory MobileNestedGitRevisionSelection.commit(
    MobileNestedGitHistoryPage page,
    MobileNestedGitCommit commit,
  ) {
    if (!page.items.contains(commit)) {
      throw ArgumentError('Select a loaded nested commit.');
    }
    return MobileNestedGitRevisionSelection._(
      page,
      'commit',
      commit.firstParent,
      commit.oid,
      null,
    );
  }

  factory MobileNestedGitRevisionSelection.branch(
    MobileNestedGitHistoryPage page,
    MobileNestedGitBranch branch,
  ) {
    if (!page.scope.localBranches!.items.contains(branch) || branch.current) {
      throw ArgumentError('Select a local comparison branch.');
    }
    return MobileNestedGitRevisionSelection._(
      page,
      'branch',
      page.scope.localBranches!.headOid,
      branch.oid,
      branch.name,
    );
  }

  Map<String, Object?> get request => {
    ...nestedHistoryAnchor(page.scope, page.scopeToken),
    'kind': kind,
    'targetCommit': targetCommit,
    'targetBranch': targetBranch,
  };

  bool matches(Map<String, Object?> raw) =>
      _same(raw, {...request, 'baseCommit': baseCommit});
}

class MobileNestedGitRevisionFile {
  const MobileNestedGitRevisionFile._(this.path, this.status);
  final String path;
  final String status;
}

class MobileNestedGitRevisionFiles {
  const MobileNestedGitRevisionFiles._(
    this.selection,
    this.revisionToken,
    this.items,
    this.truncated,
    this.omitted,
  );
  final MobileNestedGitRevisionSelection selection;
  final String revisionToken;
  final List<MobileNestedGitRevisionFile> items;
  final bool truncated;
  final int omitted;

  factory MobileNestedGitRevisionFiles.parse(
    Map<String, Object?> raw,
    MobileNestedGitRevisionSelection selection,
  ) {
    final rows = raw['items'];
    if (!selection.matches(raw) ||
        !_token(raw['revisionToken']) ||
        raw['truncated'] is! bool ||
        raw['omitted'] is! int ||
        (raw['omitted'] as int) < 0 ||
        (raw['omitted'] as int) > 4096 ||
        rows is! List ||
        rows.length > nestedRevisionFileLimit) {
      throw const FormatException('Nested revision response differs.');
    }
    final names = <String>{};
    final items = <MobileNestedGitRevisionFile>[];
    for (final row in rows) {
      if (row is! Map ||
          row['relativePath'] is! String ||
          !validNestedGitPath(row['relativePath'] as String) ||
          !names.add(row['relativePath'] as String) ||
          !const {'added', 'deleted', 'modified'}.contains(row['status'])) {
        throw const FormatException('Invalid nested revision path.');
      }
      items.add(
        MobileNestedGitRevisionFile._(
          row['relativePath'] as String,
          row['status'] as String,
        ),
      );
    }
    return MobileNestedGitRevisionFiles._(
      selection,
      raw['revisionToken'] as String,
      List.unmodifiable(items),
      raw['truncated'] as bool,
      raw['omitted'] as int,
    );
  }

  Map<String, Object?> patchRequest(String path) {
    if (!items.any((item) => item.path == path)) {
      throw ArgumentError('Select a reviewed nested revision file.');
    }
    return {
      ...selection.request,
      'revisionToken': revisionToken,
      'relativePath': path,
    };
  }

  MobileNestedGitRevisionPatch parsePatch(
    Map<String, Object?> raw,
    String path,
  ) {
    final expected = patchRequest(path);
    final patch = raw['patch'];
    if (!_same(raw, expected) ||
        !selection.matches(raw) ||
        raw['fullContext'] != false ||
        raw['truncated'] is! bool ||
        patch is! String ||
        utf8.encode(patch).length > maxScopedGitPatchBytes) {
      throw const FormatException('Nested revision patch differs.');
    }
    return MobileNestedGitRevisionPatch(patch, raw['truncated'] as bool);
  }
}

class MobileNestedGitRevisionPatch {
  const MobileNestedGitRevisionPatch(this.patch, this.truncated);
  final String patch;
  final bool truncated;
}
