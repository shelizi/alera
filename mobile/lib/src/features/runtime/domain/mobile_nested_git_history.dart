import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_scope.dart';

const mobileGitScopeHistoryCapability = 'mobileWorkspaceGitScopeHistoryV1';
const mobileGitScopeFileHistoryCapability =
    'mobileWorkspaceGitScopeFileHistoryV1';
const mobileGitScopeRemoteCapability = 'mobileWorkspaceGitScopeRemoteV1';
const mobileGitScopeSyncCapability = 'mobileWorkspaceGitScopeSyncV1';
const mobileGitScopeRemoteBranchCapability =
    'mobileWorkspaceGitScopeRemoteBranchV1';
const nestedBlamePageSize = 60;
const nestedBlameLineLimit = 10000;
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
    if (scope.readOnly) 'inspectionToken': scope.inspectionToken,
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

const mobileGitScopeTagCapability = 'mobileWorkspaceGitScopeTagV1';
const maxNestedGitTags = 512;

bool validNestedGitTagName(String name) =>
    validMobileLocalBranchName(name) &&
    validNestedGitPath(name) &&
    name
        .split('/')
        .every(
          (part) =>
              !part.endsWith('.') &&
              !part.endsWith(' ') &&
              !RegExp(
                r'^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])$',
                caseSensitive: false,
              ).hasMatch(part.split('.').first),
        );

class MobileNestedGitTag {
  const MobileNestedGitTag._(
    this.name,
    this.oid,
    this.commitOid,
    this.annotated,
    this.summary,
  );
  final String name, oid, commitOid, summary;
  final bool annotated;
  factory MobileNestedGitTag.parse(Object? raw) {
    if (raw is! Map ||
        raw['name'] is! String ||
        !validNestedGitTagName(raw['name'] as String) ||
        !_oid(raw['oid']) ||
        !_oid(raw['commitOid']) ||
        raw['annotated'] is! bool ||
        raw['summary'] is! String ||
        utf8.encode(raw['summary'] as String).length > 1200 ||
        (raw['annotated'] == false && raw['oid'] != raw['commitOid']) ||
        (raw['annotated'] == true && raw['oid'] == raw['commitOid'])) {
      throw const FormatException('Invalid nested tag.');
    }
    return MobileNestedGitTag._(
      raw['name'] as String,
      raw['oid'] as String,
      raw['commitOid'] as String,
      raw['annotated'] as bool,
      raw['summary'] as String,
    );
  }
}

class MobileNestedGitTagCatalog {
  const MobileNestedGitTagCatalog._(
    this.anchor,
    this.token,
    this.items,
    this.truncated,
    this.omitted,
    this.canMutate,
  );
  final MobileNestedGitHistoryPage anchor;
  final String token;
  final List<MobileNestedGitTag> items;
  final bool truncated, canMutate;
  final int omitted;
  static Map<String, Object?> request(MobileNestedGitHistoryPage anchor) =>
      nestedHistoryAnchor(anchor.scope, anchor.scopeToken);
  factory MobileNestedGitTagCatalog.parse(
    Map<String, Object?> raw,
    MobileNestedGitHistoryPage anchor,
  ) {
    final rows = raw['items'];
    if (!_same(raw, request(anchor)) ||
        !_token(raw['tagToken']) ||
        rows is! List ||
        rows.length > maxNestedGitTags ||
        raw['truncated'] is! bool ||
        raw['omitted'] is! int ||
        (raw['omitted'] as int) < 0 ||
        (raw['omitted'] as int) > 4096 ||
        raw['canMutate'] is! bool ||
        (raw['canMutate'] == true &&
            (raw['truncated'] == true || raw['omitted'] != 0))) {
      throw const FormatException('Nested tag catalog differs.');
    }
    final tags = rows.map(MobileNestedGitTag.parse).toList();
    if (tags.map((tag) => tag.name).toSet().length != tags.length ||
        (raw['canMutate'] == true &&
            tags.map((tag) => tag.name.toLowerCase()).toSet().length !=
                tags.length)) {
      throw const FormatException('Duplicate nested tags.');
    }
    return MobileNestedGitTagCatalog._(
      anchor,
      raw['tagToken'] as String,
      List.unmodifiable(tags),
      raw['truncated'] as bool,
      raw['omitted'] as int,
      raw['canMutate'] as bool,
    );
  }
}

enum MobileNestedGitTagAction { create, delete }

class MobileNestedGitTagSelection {
  const MobileNestedGitTagSelection._(
    this.catalog,
    this.action,
    this.name,
    this.commitOid,
    this.tagOid,
    this.message,
  );
  final MobileNestedGitTagCatalog catalog;
  final MobileNestedGitTagAction action;
  final String name, commitOid;
  final String? tagOid, message;
  static MobileNestedGitTagSelection? create(
    MobileNestedGitTagCatalog catalog,
    String name,
    MobileNestedGitCommit commit, {
    String? message,
  }) {
    final folded = name.toLowerCase();
    if (!catalog.canMutate ||
        !validNestedGitTagName(name) ||
        !catalog.anchor.items.contains(commit) ||
        catalog.items.any((tag) {
          final other = tag.name.toLowerCase();
          return other == folded ||
              other.startsWith('$folded/') ||
              folded.startsWith('$other/');
        }) ||
        (message != null &&
            (message.trim().isEmpty ||
                utf8.encode(message).length > 4096 ||
                message.runes.any(
                  (r) =>
                      (r < 32 && r != 10 && r != 9) || (r >= 127 && r <= 159),
                )))) {
      return null;
    }
    return MobileNestedGitTagSelection._(
      catalog,
      MobileNestedGitTagAction.create,
      name,
      commit.oid,
      null,
      message,
    );
  }

  static MobileNestedGitTagSelection? delete(
    MobileNestedGitTagCatalog catalog,
    MobileNestedGitTag tag,
  ) {
    if (!catalog.canMutate || !catalog.items.contains(tag)) return null;
    return MobileNestedGitTagSelection._(
      catalog,
      MobileNestedGitTagAction.delete,
      tag.name,
      tag.commitOid,
      tag.oid,
      null,
    );
  }

  Map<String, Object?> get request => {
    ...MobileNestedGitTagCatalog.request(catalog.anchor),
    'tagToken': catalog.token,
    'action': action.name,
    'name': name,
    'commitOid': commitOid,
    'tagOid': tagOid,
    'message': message,
  };
}

class MobileNestedGitTagReview {
  const MobileNestedGitTagReview._(this.selection, this.token);
  final MobileNestedGitTagSelection selection;
  final String token;
  factory MobileNestedGitTagReview.parse(
    Map<String, Object?> raw,
    MobileNestedGitTagSelection selection,
  ) {
    if (!_same(raw, selection.request) ||
        !_token(raw['reviewToken']) ||
        raw['applied'] != false ||
        raw['createdTag'] != null) {
      throw const FormatException('Nested tag review differs.');
    }
    return MobileNestedGitTagReview._(selection, raw['reviewToken'] as String);
  }
  Map<String, Object?> get applyRequest => {
    ...selection.request,
    'expectedToken': token,
    'confirmed': true,
  };
  MobileNestedGitTag? verifyReceipt(Map<String, Object?> raw) {
    if (!_same(raw, selection.request) ||
        raw['applied'] != true ||
        raw['reviewToken'] != token) {
      throw const FormatException('Nested tag receipt differs.');
    }
    if (selection.action == MobileNestedGitTagAction.delete) {
      if (raw['createdTag'] != null) {
        throw const FormatException('Unexpected tag creation.');
      }
      return null;
    }
    final tag = MobileNestedGitTag.parse(raw['createdTag']);
    if (tag.name != selection.name ||
        tag.commitOid != selection.commitOid ||
        tag.annotated != (selection.message != null)) {
      throw const FormatException('Created tag differs from review.');
    }
    return tag;
  }
}

const mobileGitScopeRemoteTagCapability = 'mobileWorkspaceGitScopeRemoteTagV1';

class MobileNestedRemoteTag {
  const MobileNestedRemoteTag(this.name, this.oid);
  final String name, oid;
}

class MobileNestedRemoteTagRow {
  const MobileNestedRemoteTagRow(this.name, this.local, this.remote);
  final String name;
  final MobileNestedGitTag? local;
  final MobileNestedRemoteTag? remote;
  bool get matches =>
      local != null && remote != null && local!.oid == remote!.oid;
}

class MobileNestedRemoteTagCatalog {
  const MobileNestedRemoteTagCatalog._(
    this.anchor,
    this.remote,
    this.token,
    this.rows,
    this.canMutate,
  );
  final MobileNestedGitHistoryPage anchor;
  final String remote, token;
  final List<MobileNestedRemoteTagRow> rows;
  final bool canMutate;
  static Map<String, Object?> request(
    MobileNestedGitHistoryPage anchor,
    String remote,
  ) {
    if (!validNestedGitTagName(remote) || remote.contains('/')) {
      throw ArgumentError('Select an ordinary configured remote.');
    }
    return {
      ...nestedHistoryAnchor(anchor.scope, anchor.scopeToken),
      'remote': remote,
    };
  }

  static bool _compatible(Iterable<String> names) {
    final seen = <String>{};
    for (final name in names) {
      final folded = name.toLowerCase();
      if (!seen.add(folded)) {
        return false;
      }
    }
    for (final name in seen) {
      for (var i = name.indexOf('/'); i >= 0; i = name.indexOf('/', i + 1)) {
        if (seen.contains(name.substring(0, i))) {
          return false;
        }
      }
    }
    return true;
  }

  static int _refOrder(String a, String b) {
    final left = utf8.encode(a), right = utf8.encode(b);
    for (var i = 0; i < left.length && i < right.length; i++) {
      if (left[i] != right[i]) {
        return left[i].compareTo(right[i]);
      }
    }
    return left.length.compareTo(right.length);
  }

  factory MobileNestedRemoteTagCatalog.parse(
    Map<String, Object?> raw,
    MobileNestedGitHistoryPage anchor,
    String remote,
  ) {
    final local = raw['local'];
    final remoteItems = raw['remoteItems'];
    if (!_same(raw, request(anchor, remote)) ||
        !_token(raw['remoteTagToken']) ||
        local is! Map ||
        local['items'] is! List ||
        local['truncated'] is! bool ||
        local['omitted'] is! int ||
        (local['omitted'] as int) < 0 ||
        (local['omitted'] as int) > 4096 ||
        local['canMutate'] is! bool ||
        (local['canMutate'] == true &&
            (local['truncated'] == true || local['omitted'] != 0)) ||
        remoteItems is! List ||
        remoteItems.length > maxNestedGitTags ||
        (local['items'] as List).length > maxNestedGitTags) {
      throw const FormatException('Remote tag catalog differs.');
    }
    final locals = <String, MobileNestedGitTag>{};
    for (final rawTag in local['items'] as List) {
      final tag = MobileNestedGitTag.parse(rawTag);
      if (locals.containsKey(tag.name)) {
        throw const FormatException('Duplicate local tag.');
      }
      locals[tag.name] = tag;
    }
    final remotes = <String, MobileNestedRemoteTag>{};
    for (final row in remoteItems) {
      if (row is! Map ||
          row['name'] is! String ||
          !validNestedGitTagName(row['name'] as String) ||
          !_oid(row['oid']) ||
          remotes.containsKey(row['name'])) {
        throw const FormatException('Invalid remote tag.');
      }
      remotes[row['name'] as String] = MobileNestedRemoteTag(
        row['name'] as String,
        row['oid'] as String,
      );
    }
    if (!_compatible(remotes.keys) ||
        (local['canMutate'] == true && !_compatible(locals.keys))) {
      throw const FormatException('Ambiguous tag names.');
    }
    final names = {...locals.keys, ...remotes.keys}.toList()..sort(_refOrder);
    return MobileNestedRemoteTagCatalog._(
      anchor,
      remote,
      raw['remoteTagToken'] as String,
      List.unmodifiable(
        names.map(
          (name) => MobileNestedRemoteTagRow(name, locals[name], remotes[name]),
        ),
      ),
      local['canMutate'] as bool,
    );
  }

  bool canFetch(MobileNestedRemoteTagRow row) =>
      canMutate &&
      rows.contains(row) &&
      row.local == null &&
      row.remote != null &&
      rows.where((r) => r.local != null).length < maxNestedGitTags &&
      _compatible([
        ...rows.where((r) => r.local != null).map((r) => r.name),
        row.name,
      ]);
  bool canPush(MobileNestedRemoteTagRow row) =>
      canMutate &&
      rows.contains(row) &&
      row.local != null &&
      row.remote == null &&
      rows.where((r) => r.remote != null).length < maxNestedGitTags &&
      _compatible([
        ...rows.where((r) => r.remote != null).map((r) => r.name),
        row.name,
      ]);
  bool canDelete(MobileNestedRemoteTagRow row) =>
      canMutate && rows.contains(row) && row.remote != null;
  List<MobileNestedRemoteTagRow> get fetchable {
    final missing = rows.where(canFetch).toList();
    if (rows.where((r) => r.local != null).length + missing.length >
        maxNestedGitTags) {
      return const [];
    }
    return List.unmodifiable(missing);
  }
}

enum MobileNestedRemoteTagAction {
  fetchTags,
  fetchTag,
  pushTag,
  deleteRemoteTag,
}

class MobileNestedRemoteTagSelection {
  const MobileNestedRemoteTagSelection._(this.catalog, this.action, this.row);
  final MobileNestedRemoteTagCatalog catalog;
  final MobileNestedRemoteTagAction action;
  final MobileNestedRemoteTagRow? row;
  static MobileNestedRemoteTagSelection? select(
    MobileNestedRemoteTagCatalog catalog,
    MobileNestedRemoteTagAction action, [
    MobileNestedRemoteTagRow? row,
  ]) {
    final allowed = switch (action) {
      MobileNestedRemoteTagAction.fetchTags =>
        row == null && catalog.fetchable.isNotEmpty,
      MobileNestedRemoteTagAction.fetchTag =>
        row != null && catalog.canFetch(row),
      MobileNestedRemoteTagAction.pushTag =>
        row != null && catalog.canPush(row),
      MobileNestedRemoteTagAction.deleteRemoteTag =>
        row != null && catalog.canDelete(row),
    };
    return allowed
        ? MobileNestedRemoteTagSelection._(catalog, action, row)
        : null;
  }

  Map<String, Object?> get request => {
    ...MobileNestedRemoteTagCatalog.request(catalog.anchor, catalog.remote),
    'remoteTagToken': catalog.token,
    'action': action.name,
    'name': row?.name,
    'localOid': row?.local?.oid,
    'remoteOid': row?.remote?.oid,
  };
  List<Map<String, Object?>> get changes => [
    for (final item in row == null ? catalog.fetchable : [row!])
      {
        'name': item.name,
        'oldOid': action == MobileNestedRemoteTagAction.deleteRemoteTag
            ? item.remote!.oid
            : null,
        'newOid': switch (action) {
          MobileNestedRemoteTagAction.fetchTags ||
          MobileNestedRemoteTagAction.fetchTag => item.remote!.oid,
          MobileNestedRemoteTagAction.pushTag => item.local!.oid,
          MobileNestedRemoteTagAction.deleteRemoteTag => null,
        },
      },
  ];
  Map<String, Object?> get plan => {'action': action.name, 'changes': changes};
}

class MobileNestedRemoteTagReview {
  const MobileNestedRemoteTagReview._(this.selection, this.token);
  final MobileNestedRemoteTagSelection selection;
  final String token;
  static bool _planMatches(
    Object? raw,
    MobileNestedRemoteTagSelection selection,
  ) {
    if (raw is! Map ||
        raw['action'] != selection.action.name ||
        raw['changes'] is! List) {
      return false;
    }
    final changes = raw['changes'] as List;
    final expected = selection.changes;
    if (changes.length != expected.length) return false;
    for (var i = 0; i < changes.length; i++) {
      final row = changes[i];
      if (row is! Map ||
          row.length != 3 ||
          !expected[i].entries.every(
            (entry) =>
                row.containsKey(entry.key) && row[entry.key] == entry.value,
          )) {
        return false;
      }
    }
    return true;
  }

  factory MobileNestedRemoteTagReview.parse(
    Map<String, Object?> raw,
    MobileNestedRemoteTagSelection selection,
  ) {
    if (!_same(raw, selection.request) ||
        !_token(raw['reviewToken']) ||
        raw['applied'] != false ||
        !_planMatches(raw['plan'], selection)) {
      throw const FormatException('Remote tag review differs.');
    }
    return MobileNestedRemoteTagReview._(
      selection,
      raw['reviewToken'] as String,
    );
  }
  Map<String, Object?> get applyRequest => {
    ...selection.request,
    'expectedToken': token,
    'confirmed': true,
  };
  void verifyReceipt(Map<String, Object?> raw) {
    if (!_same(raw, selection.request) ||
        raw['reviewToken'] != token ||
        raw['applied'] != true ||
        !_planMatches(raw['plan'], selection)) {
      throw const FormatException('Remote tag receipt differs.');
    }
  }
}

class MobileNestedGitRevisionSelection {
  const MobileNestedGitRevisionSelection._(
    this.page,
    this.kind,
    this.baseCommit,
    this.targetCommit,
    this.targetBranch, [
    this.targetTagOid,
  ]);
  final MobileNestedGitHistoryPage page;
  final String kind;
  final String? baseCommit;
  final String targetCommit;
  final String? targetBranch;
  final String? targetTagOid;

  factory MobileNestedGitRevisionSelection.tag(
    MobileNestedGitTagCatalog catalog,
    MobileNestedGitTag tag,
  ) {
    if (!catalog.items.contains(tag)) {
      throw ArgumentError('Select a verified nested tag.');
    }
    return MobileNestedGitRevisionSelection._(
      catalog.anchor,
      'tag',
      catalog.anchor.scope.localBranches!.headOid,
      tag.commitOid,
      tag.name,
      tag.oid,
    );
  }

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

  factory MobileNestedGitRevisionSelection.remote(
    MobileNestedGitRemoteCatalog catalog,
    MobileNestedGitRemoteBranch branch,
  ) {
    if (!catalog.items.contains(branch)) {
      throw ArgumentError('Select a verified remote-tracking branch.');
    }
    return MobileNestedGitRevisionSelection._(
      catalog.anchor,
      'remote',
      catalog.anchor.scope.localBranches!.headOid,
      branch.oid,
      branch.name,
    );
  }

  factory MobileNestedGitRevisionSelection.fileCommit(
    MobileNestedGitFileHistoryPage page,
    MobileNestedGitFileCommit item,
  ) {
    if (!page.items.contains(item)) {
      throw ArgumentError('Select a loaded file commit.');
    }
    return MobileNestedGitRevisionSelection._(
      page.anchor,
      'commit',
      item.commit.firstParent,
      item.commit.oid,
      null,
    );
  }

  Map<String, Object?> get request => {
    ...nestedHistoryAnchor(page.scope, page.scopeToken),
    'kind': kind,
    'targetCommit': targetCommit,
    'targetBranch': targetBranch,
    if (kind == 'tag') 'targetTagOid': targetTagOid,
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

Map<String, Object?> nestedFileInspectionRequest(
  MobileNestedGitHistoryPage anchor,
  String path,
  int offset, {
  required bool blame,
}) {
  final pageSize = blame ? nestedBlamePageSize : nestedHistoryPageSize;
  final limit = blame ? nestedBlameLineLimit : nestedHistoryLimit;
  if (!validNestedGitPath(path) ||
      offset < 0 ||
      offset >= limit ||
      offset % pageSize != 0) {
    throw ArgumentError('Invalid scoped file inspection.');
  }
  return {
    ...nestedHistoryAnchor(anchor.scope, anchor.scopeToken),
    'relativePath': path,
    'offset': offset,
  };
}

class MobileNestedGitFileCommit {
  const MobileNestedGitFileCommit._(this.commit, this.status);
  final MobileNestedGitCommit commit;
  final String status;
}

class MobileNestedGitFileHistoryPage {
  const MobileNestedGitFileHistoryPage._(
    this.anchor,
    this.path,
    this.offset,
    this.scanned,
    this.items,
    this.nextOffset,
    this.truncated,
  );
  final MobileNestedGitHistoryPage anchor;
  final String path;
  final int offset;
  final int scanned;
  final List<MobileNestedGitFileCommit> items;
  final int? nextOffset;
  final bool truncated;

  factory MobileNestedGitFileHistoryPage.parse(
    Map<String, Object?> raw,
    MobileNestedGitHistoryPage anchor,
    String path,
    int offset,
  ) {
    final expected = nestedFileInspectionRequest(
      anchor,
      path,
      offset,
      blame: false,
    );
    final rows = raw['items'];
    final scanned = raw['scanned'];
    final next = raw['nextOffset'];
    if (!_same(raw, expected) ||
        raw['truncated'] is! bool ||
        scanned is! int ||
        scanned < 0 ||
        scanned > nestedHistoryPageSize ||
        (scanned == 0 && offset != 0) ||
        rows is! List ||
        rows.length > scanned ||
        (next != null &&
            (next is! int ||
                scanned != nestedHistoryPageSize ||
                next != offset + scanned ||
                next >= nestedHistoryLimit ||
                raw['truncated'] == true)) ||
        (raw['truncated'] == true && offset + scanned != nestedHistoryLimit)) {
      throw const FormatException('Nested file history response differs.');
    }
    final seen = <String>{};
    final items = <MobileNestedGitFileCommit>[];
    for (final row in rows) {
      final commit = MobileNestedGitCommit.parse(row);
      if (row is! Map ||
          !const {'added', 'deleted', 'modified'}.contains(row['status']) ||
          !seen.add(commit.oid)) {
        throw const FormatException('Invalid nested file revision.');
      }
      items.add(MobileNestedGitFileCommit._(commit, row['status'] as String));
    }
    return MobileNestedGitFileHistoryPage._(
      anchor,
      path,
      offset,
      scanned,
      List.unmodifiable(items),
      next as int?,
      raw['truncated'] as bool,
    );
  }
}

class MobileNestedGitBlameLine {
  const MobileNestedGitBlameLine._(
    this.line,
    this.text,
    this.textTruncated,
    this.commitId,
    this.author,
    this.summary,
  );
  final int line;
  final String text;
  final bool textTruncated;
  final String commitId;
  final String author;
  final String summary;
}

class MobileNestedGitBlamePage {
  const MobileNestedGitBlamePage._(
    this.anchor,
    this.path,
    this.offset,
    this.totalLines,
    this.lines,
    this.nextOffset,
  );
  final MobileNestedGitHistoryPage anchor;
  final String path;
  final int offset;
  final int totalLines;
  final List<MobileNestedGitBlameLine> lines;
  final int? nextOffset;

  factory MobileNestedGitBlamePage.parse(
    Map<String, Object?> raw,
    MobileNestedGitHistoryPage anchor,
    String path,
    int offset,
  ) {
    final expected = nestedFileInspectionRequest(
      anchor,
      path,
      offset,
      blame: true,
    );
    final rows = raw['lines'];
    final total = raw['totalLines'];
    final next = raw['nextOffset'];
    if (!_same(raw, expected) ||
        raw['version'] != 'head' ||
        total is! int ||
        total < 0 ||
        total > nestedBlameLineLimit ||
        (offset != 0 && offset >= total) ||
        rows is! List ||
        rows.length !=
            ((total - offset) < nestedBlamePageSize
                ? total - offset
                : nestedBlamePageSize) ||
        next != (offset + rows.length < total ? offset + rows.length : null)) {
      throw const FormatException('Nested blame page differs.');
    }
    final lines = <MobileNestedGitBlameLine>[];
    for (final row in rows) {
      if (row is! Map ||
          row['line'] != offset + lines.length + 1 ||
          row['text'] is! String ||
          utf8.encode(row['text'] as String).length > 1600 ||
          row['textTruncated'] is! bool ||
          !_oid(row['commitId']) ||
          row['author'] is! String ||
          utf8.encode(row['author'] as String).length > 400 ||
          row['summary'] is! String ||
          utf8.encode(row['summary'] as String).length > 640) {
        throw const FormatException('Invalid nested blame line.');
      }
      lines.add(
        MobileNestedGitBlameLine._(
          row['line'] as int,
          row['text'] as String,
          row['textTruncated'] as bool,
          row['commitId'] as String,
          row['author'] as String,
          row['summary'] as String,
        ),
      );
    }
    return MobileNestedGitBlamePage._(
      anchor,
      path,
      offset,
      total,
      List.unmodifiable(lines),
      next as int?,
    );
  }
}

bool _remoteName(Object? value) =>
    value is String &&
    validMobileLocalBranchName(value) &&
    validNestedGitPath(value) &&
    utf8.encode(value).length <= 240;

class MobileNestedGitRemoteBranch {
  const MobileNestedGitRemoteBranch._(
    this.name,
    this.remote,
    this.branch,
    this.oid,
  );
  final String name;
  final String remote;
  final String branch;
  final String oid;
}

class MobileNestedGitRemoteCatalog {
  const MobileNestedGitRemoteCatalog._(
    this.anchor,
    this.remotes,
    this.items,
    this.truncated,
    this.omitted,
    this.upstreamState,
    this.upstreamName,
    this.upstreamOid,
    this.ahead,
    this.behind,
  );
  final MobileNestedGitHistoryPage anchor;
  final List<String> remotes;
  final List<MobileNestedGitRemoteBranch> items;
  final bool truncated;
  final int omitted;
  final String upstreamState;
  final String? upstreamName;
  final String? upstreamOid;
  final int? ahead;
  final int? behind;

  static Map<String, Object?> request(MobileNestedGitHistoryPage anchor) =>
      nestedHistoryAnchor(anchor.scope, anchor.scopeToken);

  factory MobileNestedGitRemoteCatalog.parse(
    Map<String, Object?> raw,
    MobileNestedGitHistoryPage anchor,
  ) {
    final remotes = raw['remotes'];
    final rows = raw['items'];
    final state = raw['upstreamState'];
    final name = raw['upstreamName'];
    final oid = raw['upstreamOid'];
    final ahead = raw['ahead'];
    final behind = raw['behind'];
    bool count(Object? value) =>
        value is int && value >= 0 && value <= 0x7fffffff;
    if (!_same(raw, request(anchor)) ||
        remotes is! List ||
        remotes.length > 64 ||
        remotes.any((name) => !_remoteName(name)) ||
        remotes.toSet().length != remotes.length ||
        rows is! List ||
        rows.length > 512 ||
        raw['truncated'] is! bool ||
        raw['omitted'] is! int ||
        (raw['omitted'] as int) < 0 ||
        (raw['omitted'] as int) > 4096 ||
        !const {
          'tracking',
          'missing',
          'noUpstream',
          'unsupported',
          'detached',
        }.contains(state) ||
        (state == 'detached') != (anchor.scope.branch == null) ||
        (state == 'tracking' &&
            (!_remoteName(name) ||
                !_oid(oid) ||
                !count(ahead) ||
                !count(behind))) ||
        (state == 'missing' &&
            (!_remoteName(name) ||
                oid != null ||
                ahead != null ||
                behind != null)) ||
        (state != 'tracking' &&
            state != 'missing' &&
            (name != null || oid != null || ahead != null || behind != null))) {
      throw const FormatException('Nested remote catalog differs.');
    }
    final names = remotes.cast<String>();
    String? remoteFor(String name) {
      final matches =
          names.where((remote) => name.startsWith('$remote/')).toList()
            ..sort((a, b) => b.length.compareTo(a.length));
      return matches.isEmpty ? null : matches.first;
    }

    if (name is String) {
      final remote = remoteFor(name);
      if (remote == null || !_remoteName(name.substring(remote.length + 1))) {
        throw const FormatException('Unsupported upstream mapping.');
      }
    }
    final seen = <String>{};
    final items = <MobileNestedGitRemoteBranch>[];
    for (final row in rows) {
      if (row is! Map ||
          !_remoteName(row['name']) ||
          !_remoteName(row['branch']) ||
          !names.contains(row['remote']) ||
          !_oid(row['oid']) ||
          row['name'] != "${row['remote']}/${row['branch']}" ||
          remoteFor(row['name'] as String) != row['remote'] ||
          !seen.add(row['name'] as String) ||
          (row['name'] == name && row['oid'] != oid)) {
        throw const FormatException('Invalid remote-tracking branch.');
      }
      items.add(
        MobileNestedGitRemoteBranch._(
          row['name'] as String,
          row['remote'] as String,
          row['branch'] as String,
          row['oid'] as String,
        ),
      );
    }
    if (state == 'tracking' &&
        raw['truncated'] == false &&
        !seen.contains(name)) {
      throw const FormatException('Configured upstream missing from catalog.');
    }
    return MobileNestedGitRemoteCatalog._(
      anchor,
      List.unmodifiable(names),
      List.unmodifiable(items),
      raw['truncated'] as bool,
      raw['omitted'] as int,
      state as String,
      name as String?,
      oid as String?,
      ahead as int?,
      behind as int?,
    );
  }
}

enum MobileNestedGitSyncAction {
  fetch,
  pull,
  push,
  setUpstream,
  checkoutRemote,
  publish,
  deleteRemote;

  bool get remoteBranchAction =>
      this == checkoutRemote || this == publish || this == deleteRemote;
}

bool _conflictingRefName(String a, String b) {
  final left = a.toLowerCase();
  final right = b.toLowerCase();
  return left == right ||
      left.startsWith('$right/') ||
      right.startsWith('$left/');
}

class MobileNestedGitSyncSelection {
  const MobileNestedGitSyncSelection._(
    this.catalog,
    this.action,
    this.remote,
    this.target,
  );
  final MobileNestedGitRemoteCatalog catalog;
  final MobileNestedGitSyncAction action;
  final String remote;
  final MobileNestedGitRemoteBranch? target;

  static MobileNestedGitSyncSelection? select(
    MobileNestedGitRemoteCatalog catalog,
    MobileNestedGitSyncAction action,
    String remote, {
    MobileNestedGitRemoteBranch? target,
  }) {
    final scope = catalog.anchor.scope;
    if (scope.detachedHead ||
        scope.branch == null ||
        !catalog.remotes.contains(remote) ||
        remote.contains('/') ||
        !_remoteName(remote) ||
        catalog.remotes.any(
          (other) =>
              other != remote &&
              (other.toLowerCase() == remote.toLowerCase() ||
                  other.toLowerCase().startsWith('${remote.toLowerCase()}/')),
        )) {
      return null;
    }
    if (action == MobileNestedGitSyncAction.fetch) {
      return target == null
          ? MobileNestedGitSyncSelection._(catalog, action, remote, null)
          : null;
    }
    if (action == MobileNestedGitSyncAction.publish) {
      final branch = scope.branch!;
      if (target != null ||
          catalog.upstreamState != 'noUpstream' ||
          !_remoteName(branch) ||
          branch.toLowerCase() == 'head' ||
          catalog.items.any(
            (item) =>
                item.remote == remote &&
                _conflictingRefName(item.branch, branch),
          )) {
        return null;
      }
      return MobileNestedGitSyncSelection._(catalog, action, remote, null);
    }
    if (target == null ||
        !catalog.items.contains(target) ||
        target.remote != remote) {
      return null;
    }
    if (action == MobileNestedGitSyncAction.checkoutRemote) {
      if (scope.truncated ||
          scope.items.isNotEmpty ||
          scope.localBranches == null ||
          scope.localBranches!.truncated ||
          target.branch.toLowerCase() == 'head' ||
          scope.localBranches!.items.any(
            (item) => _conflictingRefName(item.name, target.branch),
          )) {
        return null;
      }
    } else if (action == MobileNestedGitSyncAction.deleteRemote) {
      if (const {
            'head',
            'main',
            'master',
          }.contains(target.branch.toLowerCase()) ||
          target.name == catalog.upstreamName) {
        return null;
      }
    } else if (action == MobileNestedGitSyncAction.setUpstream) {
      if (!const {
            'tracking',
            'missing',
            'noUpstream',
          }.contains(catalog.upstreamState) ||
          catalog.upstreamName == target.name) {
        return null;
      }
    } else {
      if (catalog.upstreamState != 'tracking' ||
          catalog.upstreamName != target.name ||
          catalog.upstreamOid != target.oid) {
        return null;
      }
      if (action == MobileNestedGitSyncAction.pull &&
          (catalog.ahead != 0 ||
              (catalog.behind ?? 0) <= 0 ||
              scope.truncated ||
              scope.items.isNotEmpty)) {
        return null;
      }
      if (action == MobileNestedGitSyncAction.push &&
          (catalog.behind != 0 || (catalog.ahead ?? 0) <= 0)) {
        return null;
      }
    }
    return MobileNestedGitSyncSelection._(catalog, action, remote, target);
  }

  Map<String, Object?> get request => {
    ...MobileNestedGitRemoteCatalog.request(catalog.anchor),
    'action': action.name,
    'remote': remote,
    'remoteBranch': remoteBranch,
    'expectedTargetOid': target?.oid,
    'expectedUpstreamState': catalog.upstreamState,
    'expectedUpstreamName': catalog.upstreamName,
    'expectedUpstreamOid': catalog.upstreamOid,
  };

  String get head => catalog.anchor.scope.localBranches!.headOid!;
  String? get remoteBranch => action == MobileNestedGitSyncAction.publish
      ? catalog.anchor.scope.branch
      : target?.branch;
  String? get remoteTarget =>
      remoteBranch == null ? null : '$remote/$remoteBranch';
  String get resultBranch => action == MobileNestedGitSyncAction.checkoutRemote
      ? target!.branch
      : catalog.anchor.scope.branch!;
  String get resultHead =>
      action == MobileNestedGitSyncAction.pull ||
          action == MobileNestedGitSyncAction.checkoutRemote
      ? target!.oid
      : head;
}

class MobileNestedGitSyncReview {
  const MobileNestedGitSyncReview._(this.selection, this.token);
  final MobileNestedGitSyncSelection selection;
  final String token;

  factory MobileNestedGitSyncReview.parse(
    Map<String, Object?> raw,
    MobileNestedGitSyncSelection selection,
  ) {
    if (!_same(raw, selection.request) ||
        raw['applied'] != false ||
        raw['resultHeadOid'] != selection.head ||
        (selection.action.remoteBranchAction &&
            raw['resultBranch'] != selection.catalog.anchor.scope.branch) ||
        !_token(raw['reviewToken'])) {
      throw const FormatException('Nested sync review differs.');
    }
    return MobileNestedGitSyncReview._(selection, raw['reviewToken'] as String);
  }

  Map<String, Object?> get applyRequest => {
    ...selection.request,
    'expectedToken': token,
    'confirmed': true,
  };

  String verifyReceipt(Map<String, Object?> raw) {
    if (!_same(raw, selection.request) ||
        raw['applied'] != true ||
        raw['reviewToken'] != token ||
        (selection.action.remoteBranchAction &&
            raw['resultBranch'] != selection.resultBranch) ||
        raw['resultHeadOid'] != selection.resultHead) {
      throw const FormatException('Nested synchronization result differs.');
    }
    return raw['resultHeadOid'] as String;
  }
}
