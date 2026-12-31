import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_scope_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> scopeJson({String root = 'packages/inner'}) => {
  'workspaceId': 'ws',
  'gitRoot': root,
  'branch': 'main',
  'detachedHead': false,
  'checkoutSupported': false,
  'truncated': false,
  'items': [
    {
      'relativePath': 'note.txt',
      'status': 'modified',
      'staged': true,
      'unstaged': true,
      'untracked': false,
    },
    {
      'relativePath': 'new.txt',
      'status': 'added',
      'staged': false,
      'unstaged': true,
      'untracked': true,
    },
  ],
};
Map<String, Object?> patchJson({
  String root = 'packages/inner',
  String area = 'staged',
}) => {
  'workspaceId': 'ws',
  'gitRoot': root,
  'relativePath': 'note.txt',
  'area': area,
  'fullContext': false,
  'truncated': false,
  'patch': '@@ -1 +1 @@\n-old\n+inner\n',
};

class _Client implements MobileRuntimeClient {
  final statuses = <String>[];
  final patches = <(String, String, MobileGitDiffArea)>[];
  bool includeBranches = false;
  Completer<MobileWorkspaceFileDiff>? pending;
  @override
  bool get supportsNestedGitScope => true;
  @override
  bool get supportsNestedGitLinkedRead => false;
  @override
  bool get supportsNestedGitLinkedIndex => false;
  @override
  bool get supportsNestedGitLinkedCommit => false;
  @override
  bool get supportsNestedGitGitlink => false;
  @override
  bool get supportsNestedGitGitlinkUnstage => false;
  @override
  bool get supportsNestedGitSubmoduleCheckout => false;
  @override
  bool get supportsNestedGitWrites => false;
  @override
  bool get supportsNestedGitBranchWrites => false;
  @override
  bool get supportsNestedGitHistory => false;
  @override
  bool get supportsNestedGitIntegration => false;
  @override
  bool get supportsNestedGitRemoteIntegration => false;
  @override
  bool get supportsNestedGitRewrite => false;
  @override
  bool get supportsNestedGitRecovery => false;
  @override
  bool get supportsNestedGitTags => false;
  @override
  bool get supportsNestedGitRemoteTags => false;
  @override
  bool get supportsNestedGitRemote => false;
  @override
  bool get supportsNestedGitSync => false;
  @override
  bool get supportsNestedGitRemoteBranchActions => false;
  @override
  bool get supportsNestedGitStash => false;
  @override
  bool get supportsNestedGitStashBatchIgnore => false;
  @override
  bool get supportsNestedGitFileHistory => false;
  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    expect(workspaceId, 'ws');
    statuses.add(gitRoot);
    return MobileNestedGitScope.parse(
      scopeJson(root: gitRoot)
        ..addAll(includeBranches ? {'localBranches': _branchJson()} : {}),
      workspaceId,
      gitRoot,
    );
  }

  @override
  Future<MobileWorkspaceFileDiff> loadNestedGitPatch(
    MobileNestedGitScope scope,
    String path,
    MobileGitDiffArea area,
  ) async {
    patches.add((scope.gitRoot, path, area));
    if (pending != null) return pending!.future;
    return parseNestedGitPatch(
      patchJson(root: scope.gitRoot, area: area.name),
      scope,
      path,
      area,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

final _token = 'a' * 64;
final _head = 'b' * 40;
final _tree = 'c' * 40;
final _commit = 'd' * 40;

Map<String, Object?> _branchJson() => {
  'branch': 'main',
  'headOid': _head,
  'truncated': false,
  'items': [
    {'name': 'topic/feature', 'oid': _commit, 'current': false},
    {'name': 'main', 'oid': _head, 'current': true},
  ],
};

Map<String, Object?> _stageJson(
  MobileNestedGitScope scope,
  List<String> paths,
  bool stage, {
  bool applied = false,
}) => {
  'workspaceId': scope.workspaceId,
  'gitRoot': scope.gitRoot,
  'relativePaths': paths,
  'stage': stage,
  'branch': scope.branch,
  'headOid': _head,
  'reviewToken': _token,
  'applied': applied,
};
Map<String, Object?> _previewJson(MobileNestedGitScope scope) => {
  'workspaceId': scope.workspaceId,
  'gitRoot': scope.gitRoot,
  'branch': scope.branch,
  'headOid': _head,
  'indexTreeOid': _tree,
  'paths': ['note.txt'],
  'stagedFiles': 1,
  'reviewToken': _token,
};
Map<String, Object?> _receiptJson(MobileNestedGitCommitPreview preview) => {
  'workspaceId': preview.scope.workspaceId,
  'gitRoot': preview.scope.gitRoot,
  'branch': preview.branch,
  'parentOid': preview.headOid,
  'indexTreeOid': preview.indexTreeOid,
  'commitOid': _commit,
  'reviewToken': preview.reviewToken,
  'applied': true,
};

class _WriteClient extends _Client {
  final stageReviews = <(String, List<String>, bool)>[];
  final staged = <(String, List<String>, bool)>[];
  final previews = <String>[];
  final commitPatches = <String>[];
  final commits = <(String, String)>[];
  bool failStage = false;
  Completer<MobileNestedGitStageReview>? pendingReview;
  @override
  bool get supportsNestedGitWrites => true;
  @override
  Future<MobileNestedGitStageReview> reviewNestedGitStage(
    MobileNestedGitScope scope,
    List<String> paths,
    bool stage,
  ) async {
    stageReviews.add((scope.gitRoot, paths, stage));
    if (pendingReview != null) return pendingReview!.future;
    return MobileNestedGitStageReview.parse(
      _stageJson(scope, paths, stage),
      scope,
      paths,
      stage,
    );
  }

  @override
  Future<void> applyNestedGitStage(MobileNestedGitStageReview review) async {
    staged.add((review.scope.gitRoot, review.paths, review.stage));
    if (failStage) throw StateError('unconfirmed');
    review.verifyApplied(
      _stageJson(review.scope, review.paths, review.stage, applied: true),
    );
  }

  @override
  Future<MobileNestedGitCommitPreview> loadNestedGitCommitPreview(
    MobileNestedGitScope scope,
  ) async {
    previews.add(scope.gitRoot);
    return MobileNestedGitCommitPreview.parse(_previewJson(scope), scope);
  }

  @override
  Future<MobileWorkspaceFileDiff> loadNestedGitCommitPatch(
    MobileNestedGitCommitPreview preview,
    String path,
  ) async {
    commitPatches.add(path);
    return preview.parsePatch(
      patchJson(root: preview.scope.gitRoot)
        ..['reviewToken'] = preview.reviewToken,
      path,
    );
  }

  @override
  Future<String> commitNestedGit(
    MobileNestedGitCommitPreview preview,
    String message,
  ) async {
    commits.add((preview.scope.gitRoot, message));
    return preview.verifyCommit(_receiptJson(preview));
  }
}

class _BranchClient extends _WriteClient {
  final refs = <String, String>{'main': _head, 'topic/feature': _commit};
  final applied = <MobileNestedGitBranchReview>[];
  String active = 'main';
  bool dirty = false;
  bool failApply = false;

  @override
  bool get supportsNestedGitBranchWrites => true;

  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    statuses.add(gitRoot);
    final raw = scopeJson(root: gitRoot);
    raw['branch'] = active;
    if (!dirty) raw['items'] = [];
    raw['localBranches'] = {
      'branch': active,
      'headOid': refs[active],
      'truncated': false,
      'items': [
        for (final entry in refs.entries)
          {
            'name': entry.key,
            'oid': entry.value,
            'current': entry.key == active,
          },
      ],
    };
    return MobileNestedGitScope.parse(raw, workspaceId, gitRoot);
  }

  @override
  Future<MobileNestedGitBranchReview> reviewNestedGitBranch(
    MobileNestedGitScope scope,
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
    String? destination,
  ) async {
    return MobileNestedGitBranchReview.parse(
      {
        ...MobileNestedGitBranchReview.buildRequest(
          scope,
          source,
          action,
          destination,
        ),
        'reviewToken': _token,
        'applied': false,
        'resultBranch': active,
        'resultHeadOid': refs[active],
      },
      scope,
      source,
      action,
      destination,
    );
  }

  @override
  Future<void> applyNestedGitBranch(MobileNestedGitBranchReview review) async {
    applied.add(review);
    if (failApply) throw StateError('unconfirmed');
    switch (review.action) {
      case MobileNestedGitBranchAction.create:
        refs[review.destination!] = review.source.oid;
      case MobileNestedGitBranchAction.rename:
        refs.remove(review.source.name);
        refs[review.destination!] = review.source.oid;
      case MobileNestedGitBranchAction.delete:
        refs.remove(review.source.name);
      case MobileNestedGitBranchAction.checkout:
        active = review.source.name;
    }
    review.verifyApplied({
      ...review.request,
      'reviewToken': review.reviewToken,
      'applied': true,
      'resultBranch': active,
      'resultHeadOid': refs[active],
    });
  }
}

class _HistoryClient extends _Client {
  _HistoryClient() {
    includeBranches = true;
  }
  final historyOffsets = <int>[];
  final revisions = <MobileNestedGitRevisionSelection>[];
  final revisionPaths = <String>[];
  Completer<MobileNestedGitRevisionPatch>? pendingRevisionPatch;

  @override
  bool get supportsNestedGitHistory => true;

  static String oidFor(int index) =>
      index == 0 ? _head : index.toRadixString(16).padLeft(40, '0');

  @override
  Future<MobileNestedGitHistoryPage> loadNestedGitHistory(
    MobileNestedGitScope scope, {
    int offset = 0,
    String? scopeToken,
  }) async {
    historyOffsets.add(offset);
    if (offset > 0) expect(scopeToken, _token);
    return MobileNestedGitHistoryPage.parse(
      {
        ...MobileNestedGitHistoryPage.request(scope, offset, scopeToken),
        'scopeToken': _token,
        'nextOffset': offset == 0 ? 40 : null,
        'truncated': false,
        'items': [
          for (int i = offset; i < (offset == 0 ? 40 : 41); i++)
            {
              'oid': oidFor(i),
              'summary': i == 40 ? 'Old initial commit' : 'Commit $i',
              'author': 'Nested Author',
              'time': 0,
              'parentCount': i == 40 ? 0 : 1,
              'firstParent': i == 40 ? null : oidFor(i + 1),
            },
        ],
      },
      scope,
      offset,
      scopeToken,
    );
  }

  @override
  Future<MobileNestedGitRevisionFiles> loadNestedGitRevision(
    MobileNestedGitRevisionSelection selection,
  ) async {
    revisions.add(selection);
    return MobileNestedGitRevisionFiles.parse({
      ...selection.request,
      'baseCommit': selection.baseCommit,
      'revisionToken': 'f' * 64,
      'truncated': false,
      'omitted': 0,
      'items': [
        {
          'relativePath': 'note.txt',
          'status': selection.baseCommit == null ? 'added' : 'modified',
        },
      ],
    }, selection);
  }

  @override
  Future<MobileNestedGitRevisionPatch> loadNestedGitRevisionPatch(
    MobileNestedGitRevisionFiles files,
    String path,
  ) async {
    revisionPaths.add(path);
    if (pendingRevisionPatch != null) return pendingRevisionPatch!.future;
    return files.parsePatch({
      ...files.patchRequest(path),
      'baseCommit': files.selection.baseCommit,
      'patch': '@@ -1 +1 @@\n-old\n+inner\n',
      'truncated': false,
      'fullContext': false,
    }, path);
  }
}

class _LinkedReadClient extends _HistoryClient {
  _LinkedReadClient({
    this.submodule = false,
    this.recordedMatches = false,
    this.includeLinkedBranches = false,
  });
  final bool submodule, recordedMatches, includeLinkedBranches;
  @override
  bool get supportsNestedGitLinkedRead => true;
  @override
  bool get supportsNestedGitWrites => true;
  @override
  bool get supportsNestedGitBranchWrites => true;
  @override
  bool get supportsNestedGitTags => true;
  @override
  bool get supportsNestedGitIntegration => true;
  @override
  bool get supportsNestedGitRemote => true;
  @override
  bool get supportsNestedGitStash => true;
  @override
  bool get supportsNestedGitStashBatchIgnore => true;
  Map<String, Object?> linkedJson(String root) => {
    ...scopeJson(root: root),
    'rootKind': submodule ? 'submodule' : 'linkedWorktree',
    'metadataOwner': '',
    'gitlinkOid': submodule ? (recordedMatches ? _head : _commit) : null,
    'inspectionToken': '8' * 64,
    'branch': submodule ? null : 'linked/mobile',
    'detachedHead': submodule,
    if (includeLinkedBranches)
      'linkedLocalBranches': {
        'branch': submodule ? null : 'linked/mobile',
        'headOid': _head,
        'truncated': false,
        'items': [
          if (!submodule)
            {'name': 'linked/mobile', 'oid': _head, 'current': true},
          {'name': 'topic/feature', 'oid': _commit, 'current': false},
        ],
      },
    'localBranches': {
      'branch': submodule ? null : 'linked/mobile',
      'headOid': _head,
      'truncated': false,
      'items': [
        if (!submodule)
          {'name': 'linked/mobile', 'oid': _head, 'current': true},
      ],
    },
  };
  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    statuses.add(gitRoot);
    return MobileNestedGitScope.parse(
      linkedJson(gitRoot),
      workspaceId,
      gitRoot,
    );
  }

  @override
  Future<MobileWorkspaceFileDiff> loadNestedGitPatch(
    MobileNestedGitScope scope,
    String path,
    MobileGitDiffArea area,
  ) async {
    patches.add((scope.gitRoot, path, area));
    return parseNestedGitPatch(
      {
        ...patchJson(root: scope.gitRoot, area: area.name),
        'inspectionToken': scope.inspectionToken,
      },
      scope,
      path,
      area,
    );
  }
}

class _LinkedBranchCreateClient extends _LinkedReadClient {
  _LinkedBranchCreateClient({super.submodule})
    : super(includeLinkedBranches: true);
  final created = <String, String>{};
  final reviews = <MobileNestedGitBranchReview>[];
  final applied = <MobileNestedGitBranchReview>[];
  @override
  Map<String, Object?> linkedJson(String root) {
    final raw = super.linkedJson(root);
    raw['linkedIndexSupported'] = true;
    raw['linkedBranchCreateSupported'] = true;
    final catalog = raw['linkedLocalBranches'] as Map;
    catalog['items'] = [
      ...(catalog['items'] as List),
      for (final entry in created.entries)
        {'name': entry.key, 'oid': entry.value, 'current': false},
    ];
    return raw;
  }

  @override
  Future<MobileNestedGitBranchReview> reviewNestedGitBranch(
    MobileNestedGitScope scope,
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
    String? destination,
  ) async {
    final review = MobileNestedGitBranchReview.parse(
      {
        ...MobileNestedGitBranchReview.buildRequest(
          scope,
          source,
          action,
          destination,
        ),
        'reviewToken': _token,
        'applied': false,
        'resultBranch': scope.branch,
        'resultHeadOid': scope.localBranches!.headOid,
      },
      scope,
      source,
      action,
      destination,
    );
    reviews.add(review);
    return review;
  }

  @override
  Future<void> applyNestedGitBranch(MobileNestedGitBranchReview review) async {
    applied.add(review);
    created[review.destination!] = review.source.oid;
    review.verifyApplied({
      ...review.request,
      'reviewToken': review.reviewToken,
      'applied': true,
      'resultBranch': review.scope.branch,
      'resultHeadOid': review.scope.localBranches!.headOid,
    });
  }
}

class _LinkedCheckoutClient extends _LinkedBranchCreateClient {
  String active = 'linked/mobile';
  bool dirty = false, failApply = false;
  static const _occupiedName = 'peer/occupied';
  final checkoutChanges = <Map<String, Object?>>[
    {
      'path': 'note.txt',
      'status': 'modified',
      'oldOid': _head,
      'newOid': _commit,
    },
  ];

  @override
  Map<String, Object?> linkedJson(String root) {
    final raw = super.linkedJson(root);
    final refs = {
      'linked/mobile': _head,
      'topic/feature': _commit,
      _occupiedName: _head,
      ...created,
    };
    raw['branch'] = active;
    raw['detachedHead'] = false;
    raw['inspectionToken'] = active == 'linked/mobile' ? '8' * 64 : '9' * 64;
    raw['linkedBranchCheckoutOccupied'] = [_occupiedName];
    if (!dirty) raw['items'] = [];
    raw['localBranches'] = {
      'branch': active,
      'headOid': refs[active],
      'truncated': false,
      'items': [
        {'name': active, 'oid': refs[active], 'current': true},
      ],
    };
    raw['linkedLocalBranches'] = {
      'branch': active,
      'headOid': refs[active],
      'truncated': false,
      'items': [
        for (final entry in refs.entries)
          {
            'name': entry.key,
            'oid': entry.value,
            'current': entry.key == active,
          },
      ],
    };
    return raw;
  }

  @override
  Future<MobileNestedGitBranchReview> reviewNestedGitBranch(
    MobileNestedGitScope scope,
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
    String? destination,
  ) async {
    if (action != MobileNestedGitBranchAction.checkout) {
      return super.reviewNestedGitBranch(scope, source, action, destination);
    }
    final review = MobileNestedGitBranchReview.parse(
      {
        ...MobileNestedGitBranchReview.buildRequest(
          scope,
          source,
          action,
          destination,
        ),
        'reviewToken': _token,
        'applied': false,
        'resultBranch': scope.branch,
        'resultHeadOid': scope.localBranches!.headOid,
        'targetTreeOid': _head,
        'changes': checkoutChanges,
      },
      scope,
      source,
      action,
      destination,
    );
    reviews.add(review);
    return review;
  }

  @override
  Future<void> applyNestedGitBranch(MobileNestedGitBranchReview review) async {
    if (review.action != MobileNestedGitBranchAction.checkout) {
      return super.applyNestedGitBranch(review);
    }
    applied.add(review);
    if (failApply) throw StateError('unconfirmed');
    review.verifyApplied({
      ...review.request,
      'reviewToken': review.reviewToken,
      'applied': true,
      'resultBranch': review.source.name,
      'resultHeadOid': review.source.oid,
      'targetTreeOid': review.targetTreeOid,
      'changes': checkoutChanges,
    });
    active = review.source.name;
  }
}

class _LinkedBranchEditClient extends _LinkedCheckoutClient {
  final removed = <String>{};
  bool editSupported = true, refuseDelete = false;

  @override
  Map<String, Object?> linkedJson(String root) {
    final raw = super.linkedJson(root);
    if (editSupported) raw['linkedBranchEditSupported'] = true;
    final catalog = raw['linkedLocalBranches'] as Map;
    catalog['items'] = [
      for (final item in catalog['items'] as List)
        if (!removed.contains(item['name'])) item,
      {'name': 'Main', 'oid': _head, 'current': false},
    ];
    return raw;
  }

  @override
  Future<MobileNestedGitBranchReview> reviewNestedGitBranch(
    MobileNestedGitScope scope,
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
    String? destination,
  ) async {
    if (action == MobileNestedGitBranchAction.delete && refuseDelete) {
      throw StateError('not fully merged');
    }
    return super.reviewNestedGitBranch(scope, source, action, destination);
  }

  @override
  Future<void> applyNestedGitBranch(MobileNestedGitBranchReview review) async {
    if (review.action != MobileNestedGitBranchAction.rename &&
        review.action != MobileNestedGitBranchAction.delete) {
      return super.applyNestedGitBranch(review);
    }
    applied.add(review);
    if (failApply) throw StateError('unconfirmed');
    review.verifyApplied({
      ...review.request,
      'reviewToken': review.reviewToken,
      'applied': true,
      'resultBranch': review.scope.branch,
      'resultHeadOid': review.scope.localBranches!.headOid,
    });
    removed.add(review.source.name);
    created.remove(review.source.name);
    if (review.destination != null) {
      created[review.destination!] = review.source.oid;
    }
  }
}

class _GitlinkClient extends _LinkedReadClient {
  _GitlinkClient({super.submodule = true});
  bool gitlinkEnabled = true, failApply = false, staged = false;
  final reviews = <MobileNestedGitScope>[];
  final applies = <MobileNestedGitlinkReview>[];

  @override
  bool get supportsNestedGitGitlink => gitlinkEnabled;

  @override
  Map<String, Object?> linkedJson(String root) => {
    ...super.linkedJson(root),
    if (staged) 'gitlinkOid': _head,
    if (staged) 'inspectionToken': '9' * 64,
  };

  Map<String, Object?> gitlinkJson(MobileNestedGitScope scope) => {
    ...MobileNestedGitlinkReview.request(scope),
    'reviewToken': _token,
    'applied': false,
    'newInspectionToken': null,
    'plan': {
      'parentRoot': scope.metadataOwner,
      'relativePath': scope.metadataOwner!.isEmpty
          ? scope.gitRoot
          : scope.gitRoot.substring(scope.metadataOwner!.length + 1),
      'parentBranch': 'main',
      'parentHeadOid': '6' * 40,
      'parentHeadGitlinkOid': null,
      'previousGitlinkOid': scope.gitlinkOid,
      'newGitlinkOid': scope.localBranches!.headOid,
    },
  };
  @override
  Future<MobileNestedGitlinkReview> reviewNestedGitlink(
    MobileNestedGitScope scope,
  ) async {
    reviews.add(scope);
    return MobileNestedGitlinkReview.parse(gitlinkJson(scope), scope);
  }

  @override
  Future<String> applyNestedGitlink(MobileNestedGitlinkReview review) async {
    applies.add(review);
    if (failApply) throw StateError('Unknown gitlink result');
    final token = review.verifyReceipt({
      ...gitlinkJson(review.scope),
      'applied': true,
      'newInspectionToken': '9' * 64,
    });
    staged = true;
    return token;
  }
}

class _SubmoduleCheckoutClient extends _GitlinkClient {
  bool unstageEnabled = true,
      checkoutEnabled = true,
      checkedOut = false,
      dirty = false;
  bool unstageStaged = true;
  String childHead = _head;
  final checkoutReviews = <MobileNestedSubmoduleCheckoutReview>[];
  final checkoutApplies = <MobileNestedSubmoduleCheckoutReview>[];
  @override
  bool get supportsNestedGitLinkedIndex => true;
  @override
  bool get supportsNestedGitGitlinkUnstage => unstageEnabled;
  @override
  bool get supportsNestedGitSubmoduleCheckout => checkoutEnabled;
  @override
  Map<String, Object?> linkedJson(String root) => {
    ...super.linkedJson(root),
    'gitlinkOid': unstageStaged ? _head : _commit,
    'inspectionToken': checkedOut
        ? 'a' * 64
        : unstageStaged
        ? '8' * 64
        : '9' * 64,
    'items': dirty ? scopeJson(root: root)['items'] : [],
    'linkedIndexSupported': true,
    if (unstageStaged)
      'parentGitlinkUnstage': {
        'parentHeadOid': '6' * 40,
        'parentHeadGitlinkOid': _commit,
      },
    'submoduleCheckoutSupported': !unstageStaged && !checkedOut && !dirty,
    'localBranches': {
      'branch': null,
      'headOid': childHead,
      'truncated': false,
      'items': [],
    },
  };
  Map<String, Object?> unstageJson(MobileNestedGitScope scope) => {
    ...MobileNestedGitlinkReview.request(scope, unstage: true),
    'reviewToken': _token,
    'applied': false,
    'newInspectionToken': null,
    'plan': {
      'parentRoot': scope.metadataOwner,
      'relativePath': scope.gitRoot,
      'parentBranch': 'main',
      'parentHeadOid': '6' * 40,
      'parentHeadGitlinkOid': _commit,
      'previousGitlinkOid': scope.gitlinkOid,
      'newGitlinkOid': _commit,
    },
  };
  @override
  Future<MobileNestedGitlinkReview> reviewNestedGitlinkUnstage(
    MobileNestedGitScope scope,
  ) async =>
      MobileNestedGitlinkReview.parse(unstageJson(scope), scope, unstage: true);
  @override
  Future<String> applyNestedGitlink(MobileNestedGitlinkReview review) async {
    if (!review.unstage) return super.applyNestedGitlink(review);
    applies.add(review);
    if (failApply) throw StateError('Unknown gitlink result');
    final token = review.verifyReceipt({
      ...unstageJson(review.scope),
      'applied': true,
      'newInspectionToken': '9' * 64,
    });
    unstageStaged = false;
    return token;
  }

  Map<String, Object?> checkoutJson(MobileNestedGitScope scope) => {
    ...MobileNestedSubmoduleCheckoutReview.request(scope),
    'reviewToken': _token,
    'applied': false,
    'newInspectionToken': null,
    'plan': {
      'parentRoot': scope.metadataOwner,
      'parentBranch': 'main',
      'parentHeadOid': '6' * 40,
      'previousHeadOid': scope.localBranches!.headOid,
      'targetOid': scope.gitlinkOid,
      'targetTreeOid': '5' * 40,
      'detached': true,
      'retainedRef': 'refs/heads/mobile/saved',
      'retainedOid': _head,
      'changes': [
        {
          'path': 'note.txt',
          'status': 'modified',
          'oldOid': '3' * 40,
          'newOid': '4' * 40,
        },
      ],
    },
  };
  @override
  Future<MobileNestedSubmoduleCheckoutReview> reviewNestedSubmoduleCheckout(
    MobileNestedGitScope scope,
  ) async {
    final review = MobileNestedSubmoduleCheckoutReview.parse(
      checkoutJson(scope),
      scope,
    );
    checkoutReviews.add(review);
    return review;
  }

  @override
  Future<String> applyNestedSubmoduleCheckout(
    MobileNestedSubmoduleCheckoutReview review,
  ) async {
    checkoutApplies.add(review);
    if (failApply) throw StateError('Unknown checkout result');
    final token = review.verifyReceipt({
      ...checkoutJson(review.scope),
      'applied': true,
      'newInspectionToken': 'a' * 64,
    });
    checkedOut = true;
    childHead = review.targetOid;
    return token;
  }
}

class _LinkedWriteClient extends _LinkedReadClient {
  _LinkedWriteClient({super.submodule});
  bool indexEnabled = true, commitEnabled = true;
  final stageApplies = <MobileNestedGitStageReview>[];
  final commitApplies = <MobileNestedGitCommitPreview>[];
  @override
  bool get supportsNestedGitLinkedIndex => indexEnabled;
  @override
  bool get supportsNestedGitLinkedCommit => commitEnabled;
  @override
  Map<String, Object?> linkedJson(String root) => {
    ...super.linkedJson(root),
    'linkedIndexSupported': true,
    'linkedCommitSupported': !submodule,
  };
  Map<String, Object?> stageJson(
    MobileNestedGitScope scope,
    List<String> paths,
    bool stage, {
    bool applied = false,
  }) => {
    ..._stageJson(scope, paths, stage, applied: applied),
    'inspectionToken': scope.inspectionToken,
  };
  @override
  Future<MobileNestedGitStageReview> reviewNestedGitStage(
    MobileNestedGitScope scope,
    List<String> paths,
    bool stage,
  ) async => MobileNestedGitStageReview.parse(
    stageJson(scope, paths, stage),
    scope,
    paths,
    stage,
  );
  @override
  Future<void> applyNestedGitStage(MobileNestedGitStageReview review) async {
    review.verifyApplied(
      stageJson(review.scope, review.paths, review.stage, applied: true),
    );
    stageApplies.add(review);
  }

  @override
  Future<MobileNestedGitCommitPreview> loadNestedGitCommitPreview(
    MobileNestedGitScope scope,
  ) async => MobileNestedGitCommitPreview.parse({
    ..._previewJson(scope),
    'inspectionToken': scope.inspectionToken,
  }, scope);
  @override
  Future<MobileWorkspaceFileDiff> loadNestedGitCommitPatch(
    MobileNestedGitCommitPreview preview,
    String path,
  ) async => preview.parsePatch({
    ...patchJson(root: preview.scope.gitRoot, area: 'staged'),
    'inspectionToken': preview.scope.inspectionToken,
    'reviewToken': preview.reviewToken,
  }, path);
  @override
  Future<String> commitNestedGit(
    MobileNestedGitCommitPreview preview,
    String message,
  ) async {
    commitApplies.add(preview);
    return preview.verifyCommit({
      ..._receiptJson(preview),
      'inspectionToken': preview.scope.inspectionToken,
    });
  }
}

class _IntegrationClient extends _HistoryClient {
  bool enabled = true, dirty = false, conflict = true, failApply = false;
  bool recovery = false;
  String head = _head;
  final reviews = <MobileNestedIntegrationSelection>[];
  final applies = <MobileNestedIntegrationReview>[];

  @override
  bool get supportsNestedGitIntegration => enabled;
  @override
  bool get supportsNestedGitRecovery => recovery;
  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    statuses.add(gitRoot);
    return MobileNestedGitScope.parse(
      {
        ...scopeJson(root: gitRoot),
        if (!dirty) 'items': [],
        'localBranches': {
          'branch': 'main',
          'headOid': head,
          'truncated': false,
          'items': [
            {'name': 'topic/feature', 'oid': _commit, 'current': false},
            {'name': 'topic/merge', 'oid': 'e' * 40, 'current': false},
            {'name': 'main', 'oid': head, 'current': true},
          ],
        },
      },
      workspaceId,
      gitRoot,
    );
  }

  @override
  Future<MobileNestedGitHistoryPage> loadNestedGitHistory(
    MobileNestedGitScope scope, {
    int offset = 0,
    String? scopeToken,
  }) async => MobileNestedGitHistoryPage.parse(
    {
      ...MobileNestedGitHistoryPage.request(scope, offset, scopeToken),
      'scopeToken': _token,
      'nextOffset': null,
      'truncated': false,
      'items': [
        {
          'oid': head,
          'summary': 'HEAD',
          'author': 'Test',
          'time': 0,
          'parentCount': 1,
          'firstParent': '1' * 40,
        },
        {
          'oid': '1' * 40,
          'summary': 'Older commit',
          'author': 'Test',
          'time': 0,
          'parentCount': 0,
          'firstParent': null,
        },
      ],
    },
    scope,
    offset,
    scopeToken,
  );

  Map<String, Object?> catalogJson(MobileNestedGitHistoryPage anchor) => {
    ...MobileNestedIntegrationCatalog.request(anchor),
    'integrationToken': _token,
    'branch': 'main',
    'headOid': head,
    'clean': !dirty,
    'truncated': false,
    'omitted': 0,
    'items': [
      {
        'name': 'topic/feature',
        'oid': _commit,
        'parentCount': 1,
        'summary': 'Feature',
      },
      {
        'name': 'topic/merge',
        'oid': 'e' * 40,
        'parentCount': 2,
        'summary': 'Merge commit',
      },
    ],
  };

  @override
  Future<MobileNestedIntegrationCatalog> loadNestedGitIntegration(
    MobileNestedGitHistoryPage anchor,
  ) async => MobileNestedIntegrationCatalog.parse(catalogJson(anchor), anchor);

  Map<String, Object?> reviewJson(MobileNestedIntegrationSelection selection) {
    final needsChoice = conflict && selection.choices.isEmpty;
    final result = needsChoice
        ? 'conflict'
        : switch (selection.action) {
            MobileNestedIntegrationAction.merge =>
              conflict ? 'mergeCommit' : 'fastForward',
            MobileNestedIntegrationAction.cherryPick => 'cherryPick',
            MobileNestedIntegrationAction.revert => 'revert',
            _ => throw StateError('Expected non-rewrite integration'),
          };
    return {
      ...selection.request,
      'reviewToken': _token,
      'applied': false,
      'resultHeadOid': head,
      'plan': {
        'result': result,
        'treeOid': needsChoice ? null : _tree,
        'canApply': !needsChoice,
        'conflicts': [
          if (conflict)
            {
              'path': 'note.txt',
              'resolvable': true,
              'base': 'old\n',
              'ours': 'current\n',
              'theirs': 'incoming\n',
              'choice': selection.choices['note.txt']?.name,
              if (recovery) 'manualEditable': true,
              if (selection.choices['note.txt'] ==
                  MobileNestedConflictChoice.manual)
                'content': selection.manualContents['note.txt'],
            },
        ],
        'changes': [
          if (!needsChoice)
            {
              'path': 'note.txt',
              'status': 'modified',
              'oldOid': '1' * 40,
              'newOid': '2' * 40,
            },
        ],
      },
    };
  }

  @override
  Future<MobileNestedIntegrationReview> reviewNestedGitIntegration(
    MobileNestedIntegrationSelection selection,
  ) async {
    reviews.add(selection);
    return MobileNestedIntegrationReview.parse(
      reviewJson(selection),
      selection,
    );
  }

  @override
  Future<String> applyNestedGitIntegration(
    MobileNestedIntegrationReview review,
  ) async {
    applies.add(review);
    if (failApply) throw StateError('unknown result');
    final raw = reviewJson(review.selection);
    final result = review.result == 'fastForward'
        ? review.selection.target.oid
        : '9' * 40;
    final verified = review.verifyReceipt({
      ...raw,
      'applied': true,
      'resultHeadOid': result,
    });
    head = verified;
    return head;
  }
}

class _RewriteClient extends _IntegrationClient {
  bool rewriteEnabled = true, blocked = false;
  @override
  bool get supportsNestedGitRewrite => rewriteEnabled;
  @override
  Map<String, Object?> catalogJson(MobileNestedGitHistoryPage anchor) => {
    ...super.catalogJson(anchor),
    'canReset': true,
  };
  @override
  Map<String, Object?> reviewJson(MobileNestedIntegrationSelection selection) {
    if (!selection.action.isRewrite) return super.reviewJson(selection);
    final action = selection.action;
    final target = selection.target.oid;
    final soft = action == MobileNestedIntegrationAction.resetSoft;
    final mixed = action == MobileNestedIntegrationAction.resetMixed;
    final drop = action == MobileNestedIntegrationAction.dropCommit;
    final rebase = action == MobileNestedIntegrationAction.rebase;
    final result = blocked && rebase ? 'rewriteBlocked' : action.name;
    final canApply = result != 'rewriteBlocked';
    final base = drop ? '1' * 40 : target;
    final newHead = rebase ? '9' * 40 : base;
    return {
      ...selection.request,
      'reviewToken': _token,
      'applied': false,
      'resultHeadOid': head,
      'plan': {
        'result': result,
        'treeOid': canApply ? _tree : null,
        'canApply': canApply,
        'conflicts': [],
        'changes': [
          if (canApply && target != head)
            {
              'path': 'note.txt',
              'status': 'modified',
              'oldOid': '2' * 40,
              'newOid': '3' * 40,
            },
        ],
        'rewrite': {
          'previousHeadOid': head,
          'newHeadOid': canApply ? newHead : null,
          'baseOid': base,
          'droppedOid': drop ? target : null,
          'replayed': [
            if (rebase && canApply)
              {'oldOid': head, 'newOid': newHead, 'summary': 'HEAD'},
          ],
          'blocked': canApply
              ? null
              : {
                  'commitOid': head,
                  'reason': 'conflict',
                  'paths': ['note.txt'],
                },
          'preservesIndex': soft,
          'preservesWorkingFiles': soft || mixed,
          'indexChanges': [
            if (canApply && !soft)
              {
                'path': 'note.txt',
                'status': 'modified',
                'oldOid': '2' * 40,
                'newOid': '3' * 40,
              },
          ],
          'reviewedPaths': ['note.txt'],
        },
      },
    };
  }

  @override
  Future<String> applyNestedGitIntegration(
    MobileNestedIntegrationReview review,
  ) async {
    if (!review.selection.action.isRewrite) {
      return super.applyNestedGitIntegration(review);
    }
    applies.add(review);
    if (failApply) throw StateError('unknown rewrite result');
    final raw = reviewJson(review.selection);
    final verified = review.verifyReceipt({
      ...raw,
      'applied': true,
      'resultHeadOid': review.rewrite!.newHeadOid,
    });
    head = verified;
    return head;
  }
}

class _RecoveryClient extends _IntegrationClient {
  _RecoveryClient() {
    dirty = true;
    recovery = true;
  }
  String operation = 'merge';
  bool unresolved = true;
  bool abortAllowed = true;
  final recoveryReviews = <MobileNestedRecoverySelection>[];
  final recoveryApplies = <MobileNestedRecoveryReview>[];

  Map<String, Object?> snapshotJson() => {
    'operation': operation,
    'targetOid': operation == 'clean' ? null : _commit,
    'conflicts': [
      if (operation != 'clean' && unresolved)
        {
          'path': 'note.txt',
          'resolvable': true,
          'manualEditable': true,
          'editable': true,
          'base': 'old\n',
          'ours': 'current\n',
          'theirs': 'incoming\n',
          'working':
              '<<<<<<< HEAD\ncurrent\n=======\nincoming\n>>>>>>> topic\n',
          'workingSha256': _token,
        },
    ],
    'paths': operation == 'clean' ? <String>[] : ['note.txt'],
    'canContinue': operation != 'clean' && !unresolved,
    'canAbort': operation != 'clean' && abortAllowed,
    'message': operation == 'clean' ? '' : 'Merge topic',
  };
  @override
  Future<MobileNestedRecoveryState> loadNestedGitRecovery(
    MobileNestedGitHistoryPage anchor,
  ) async => MobileNestedRecoveryState.parse({
    ...MobileNestedRecoveryState.request(anchor),
    'recoveryToken': _token,
    'state': snapshotJson(),
  }, anchor);

  Map<String, Object?> recoveryJson(MobileNestedRecoverySelection selection) =>
      {
        ...selection.request,
        'reviewToken': _token,
        'applied': false,
        'plan': selection.plan,
        'resultHeadOid': head,
        'state': snapshotJson(),
      };
  @override
  Future<MobileNestedRecoveryReview> reviewNestedGitRecovery(
    MobileNestedRecoverySelection selection,
  ) async {
    recoveryReviews.add(selection);
    return MobileNestedRecoveryReview.parse(recoveryJson(selection), selection);
  }

  @override
  Future<MobileNestedRecoveryReceipt> applyNestedGitRecovery(
    MobileNestedRecoveryReview review,
  ) async {
    recoveryApplies.add(review);
    if (failApply) throw StateError('unknown recovery result');
    final raw = recoveryJson(review.selection);
    switch (review.selection.action) {
      case MobileNestedRecoveryAction.resolve:
        unresolved = false;
      case MobileNestedRecoveryAction.continueOperation:
        operation = 'clean';
        dirty = false;
        head = '9' * 40;
      case MobileNestedRecoveryAction.abort:
        operation = 'clean';
        dirty = false;
    }
    return review.verifyReceipt({
      ...raw,
      'applied': true,
      'resultHeadOid': head,
      'state': snapshotJson(),
    });
  }
}

class _TagClient extends _HistoryClient {
  bool enabled = true, failApply = false;
  final tags = <Map<String, Object?>>[
    {
      'name': 'release/v1',
      'oid': _HistoryClient.oidFor(1),
      'commitOid': _HistoryClient.oidFor(1),
      'annotated': false,
      'summary': 'First release',
    },
    {
      'name': 'release/v2',
      'oid': 'e' * 40,
      'commitOid': _HistoryClient.oidFor(2),
      'annotated': true,
      'summary': 'Second release',
    },
  ];
  final reviews = <MobileNestedGitTagSelection>[];
  final applies = <MobileNestedGitTagReview>[];
  @override
  bool get supportsNestedGitTags => enabled;
  Map<String, Object?> tagJson(MobileNestedGitHistoryPage anchor) => {
    ...MobileNestedGitTagCatalog.request(anchor),
    'tagToken': _token,
    'items': tags.map((item) => Map<String, Object?>.from(item)).toList(),
    'truncated': false,
    'omitted': 0,
    'canMutate': true,
  };
  @override
  Future<MobileNestedGitTagCatalog> loadNestedGitTags(
    MobileNestedGitHistoryPage anchor,
  ) async => MobileNestedGitTagCatalog.parse(tagJson(anchor), anchor);
  @override
  Future<MobileNestedGitTagReview> reviewNestedGitTag(
    MobileNestedGitTagSelection selection,
  ) async {
    reviews.add(selection);
    return MobileNestedGitTagReview.parse({
      ...selection.request,
      'reviewToken': _token,
      'applied': false,
      'createdTag': null,
    }, selection);
  }

  @override
  Future<MobileNestedGitTag?> applyNestedGitTag(
    MobileNestedGitTagReview review,
  ) async {
    applies.add(review);
    if (failApply) throw StateError('unconfirmed');
    final selection = review.selection;
    Map<String, Object?>? created;
    if (selection.action == MobileNestedGitTagAction.create) {
      created = {
        'name': selection.name,
        'oid': selection.message == null ? selection.commitOid : 'f' * 40,
        'commitOid': selection.commitOid,
        'annotated': selection.message != null,
        'summary': selection.message?.split('\n').first ?? 'Created',
      };
      tags.add(created);
      tags.sort((a, b) => (a['name'] as String).compareTo(b['name'] as String));
    } else {
      tags.removeWhere(
        (row) =>
            row['name'] == selection.name && row['oid'] == selection.tagOid,
      );
    }
    return review.verifyReceipt({
      ...selection.request,
      'reviewToken': review.token,
      'applied': true,
      'createdTag': created,
    });
  }
}

class _RemoteTagClient extends _TagClient {
  bool remoteTagsEnabled = true;
  final remoteTags = <String, String>{
    'release/v2': 'f' * 40,
    'release/v3': '3' * 40,
    'release/v4': '4' * 40,
  };
  final remoteReviews = <MobileNestedRemoteTagSelection>[];
  final remoteApplies = <MobileNestedRemoteTagReview>[];
  @override
  bool get supportsNestedGitRemote => true;
  @override
  bool get supportsNestedGitRemoteTags => remoteTagsEnabled;
  @override
  Future<MobileNestedGitRemoteCatalog> loadNestedGitRemoteStatus(
    MobileNestedGitHistoryPage anchor,
  ) async => MobileNestedGitRemoteCatalog.parse({
    ...MobileNestedGitRemoteCatalog.request(anchor),
    'remotes': ['origin'],
    'items': [],
    'upstreamState': 'noUpstream',
    'upstreamName': null,
    'upstreamOid': null,
    'ahead': null,
    'behind': null,
    'truncated': false,
    'omitted': 0,
  }, anchor);
  Map<String, Object?> remoteTagJson(
    MobileNestedGitHistoryPage anchor,
    String remote,
  ) => {
    ...MobileNestedRemoteTagCatalog.request(anchor, remote),
    'remoteTagToken': _token,
    'local': {
      'items': tags.map((row) => Map<String, Object?>.of(row)).toList(),
      'canMutate': true,
      'truncated': false,
      'omitted': 0,
    },
    'remoteItems': [
      for (final entry in remoteTags.entries)
        {'name': entry.key, 'oid': entry.value},
    ],
  };
  @override
  Future<MobileNestedRemoteTagCatalog> loadNestedGitRemoteTags(
    MobileNestedGitHistoryPage anchor,
    String remote,
  ) async => MobileNestedRemoteTagCatalog.parse(
    remoteTagJson(anchor, remote),
    anchor,
    remote,
  );
  Map<String, Object?> remoteReviewJson(
    MobileNestedRemoteTagSelection selection,
  ) => {
    ...selection.request,
    'reviewToken': _token,
    'applied': false,
    'plan': selection.plan,
  };
  @override
  Future<MobileNestedRemoteTagReview> reviewNestedGitRemoteTag(
    MobileNestedRemoteTagSelection selection,
  ) async {
    remoteReviews.add(selection);
    return MobileNestedRemoteTagReview.parse(
      remoteReviewJson(selection),
      selection,
    );
  }

  @override
  Future<void> applyNestedGitRemoteTag(
    MobileNestedRemoteTagReview review,
  ) async {
    remoteApplies.add(review);
    if (failApply) throw StateError('unknown remote tag result');
    final selection = review.selection;
    review.verifyReceipt({...remoteReviewJson(selection), 'applied': true});
    for (final change in selection.changes) {
      final name = change['name'] as String;
      switch (selection.action) {
        case MobileNestedRemoteTagAction.fetchTags:
        case MobileNestedRemoteTagAction.fetchTag:
          final oid = change['newOid'] as String;
          tags.add({
            'name': name,
            'oid': oid,
            'commitOid': oid,
            'annotated': false,
            'summary': 'Fetched',
          });
        case MobileNestedRemoteTagAction.pushTag:
          remoteTags[name] = change['newOid'] as String;
        case MobileNestedRemoteTagAction.deleteRemoteTag:
          remoteTags.remove(name);
      }
    }
  }
}

class _RemoteIntegrationClient extends _RewriteClient {
  bool remoteIntegrationEnabled = true;
  bool remoteComplete = true;
  @override
  bool get supportsNestedGitRemoteIntegration => remoteIntegrationEnabled;
  @override
  Map<String, Object?> catalogJson(MobileNestedGitHistoryPage anchor) => {
    ...super.catalogJson(anchor),
    'remoteComplete': remoteComplete,
    'remoteItems': [
      {
        'name': 'origin/topic/feature',
        'oid': '7' * 40,
        'parentCount': 1,
        'summary': 'Remote tip',
      },
      {
        'name': 'topic/feature',
        'oid': '8' * 40,
        'parentCount': 1,
        'summary': 'Remote with same display name',
      },
    ],
  };
}

class _RemoteClient extends _HistoryClient {
  final anchors = <MobileNestedGitHistoryPage>[];
  Completer<MobileNestedGitRemoteCatalog>? pendingRemote;
  @override
  bool get supportsNestedGitRemote => true;

  Map<String, Object?> remoteJson(MobileNestedGitHistoryPage anchor) => {
    ...MobileNestedGitRemoteCatalog.request(anchor),
    'remotes': ['origin', 'upstream'],
    'items': [
      {
        'name': 'origin/main',
        'remote': 'origin',
        'branch': 'main',
        'oid': _commit,
      },
      {
        'name': 'upstream/topic',
        'remote': 'upstream',
        'branch': 'topic',
        'oid': _head,
      },
    ],
    'upstreamState': 'tracking',
    'upstreamName': 'origin/main',
    'upstreamOid': _commit,
    'ahead': 2,
    'behind': 1,
    'truncated': false,
    'omitted': 0,
  };

  @override
  Future<MobileNestedGitRemoteCatalog> loadNestedGitRemoteStatus(
    MobileNestedGitHistoryPage anchor,
  ) async {
    anchors.add(anchor);
    return pendingRemote?.future ??
        MobileNestedGitRemoteCatalog.parse(remoteJson(anchor), anchor);
  }
}

class _SyncClient extends _RemoteClient {
  final reviews = <MobileNestedGitSyncSelection>[];
  final applies = <MobileNestedGitSyncReview>[];
  String head = _head;
  String branch = 'main';
  String? upstream = 'origin/main';
  bool remoteBranchActions = false;
  final removedTargets = <String>{};
  final publishedTargets = <String, String>{};
  int ahead = 0;
  int behind = 1;
  bool dirty = false;
  bool failApply = false;
  @override
  bool get supportsNestedGitSync => true;
  @override
  bool get supportsNestedGitRemoteBranchActions => remoteBranchActions;

  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    statuses.add(gitRoot);
    return MobileNestedGitScope.parse(
      {
        ...scopeJson(root: gitRoot),
        'branch': branch,
        if (!dirty) 'items': [],
        'localBranches': {
          'branch': branch,
          'headOid': head,
          'truncated': false,
          'items': [
            {'name': branch, 'oid': head, 'current': true},
          ],
        },
      },
      workspaceId,
      gitRoot,
    );
  }

  @override
  Future<MobileNestedGitHistoryPage> loadNestedGitHistory(
    MobileNestedGitScope scope, {
    int offset = 0,
    String? scopeToken,
  }) async => MobileNestedGitHistoryPage.parse(
    {
      ...MobileNestedGitHistoryPage.request(scope, offset, scopeToken),
      'scopeToken': _token,
      'nextOffset': null,
      'truncated': false,
      'items': [
        {
          'oid': scope.localBranches!.headOid,
          'summary': 'HEAD',
          'author': 'Test',
          'time': 0,
          'parentCount': 0,
          'firstParent': null,
        },
      ],
    },
    scope,
    offset,
    scopeToken,
  );

  @override
  Map<String, Object?> remoteJson(MobileNestedGitHistoryPage anchor) {
    final raw = super.remoteJson(anchor);
    final rows = (raw['items'] as List).cast<Map<String, Object?>>();
    final items = <Map<String, Object?>>[
      for (final row in rows)
        if (!removedTargets.contains(row['name'])) row,
      for (final entry in publishedTargets.entries)
        {
          'name': entry.key,
          'remote': entry.key.split('/').first,
          'branch': entry.key.substring(entry.key.indexOf('/') + 1),
          'oid': entry.value,
        },
    ];
    final selected = items
        .where((item) => item['name'] == upstream)
        .firstOrNull;
    return {
      ...raw,
      'items': items,
      'ahead': upstream == null ? null : ahead,
      'behind': upstream == null ? null : behind,
      'upstreamState': upstream == null ? 'noUpstream' : 'tracking',
      'upstreamName': upstream,
      'upstreamOid': selected?['oid'],
    };
  }

  @override
  Future<MobileNestedGitSyncReview> reviewNestedGitSync(
    MobileNestedGitSyncSelection selection,
  ) async {
    reviews.add(selection);
    return MobileNestedGitSyncReview.parse({
      ...selection.request,
      'reviewToken': _token,
      'applied': false,
      'resultBranch': selection.catalog.anchor.scope.branch,
      'resultHeadOid': selection.head,
    }, selection);
  }

  @override
  Future<String> applyNestedGitSync(MobileNestedGitSyncReview review) async {
    applies.add(review);
    if (failApply) throw StateError('Unconfirmed sync');
    final selection = review.selection;
    if (selection.action == MobileNestedGitSyncAction.pull) {
      head = selection.resultHead;
      behind = 0;
    } else if (selection.action == MobileNestedGitSyncAction.push) {
      ahead = 0;
    } else if (selection.action == MobileNestedGitSyncAction.setUpstream) {
      upstream = selection.target!.name;
      ahead = 0;
      behind = 0;
    } else if (selection.action == MobileNestedGitSyncAction.checkoutRemote) {
      branch = selection.resultBranch;
      head = selection.resultHead;
      upstream = selection.remoteTarget;
      ahead = behind = 0;
    } else if (selection.action == MobileNestedGitSyncAction.publish) {
      upstream = selection.remoteTarget;
      publishedTargets[upstream!] = head;
      ahead = behind = 0;
    } else if (selection.action == MobileNestedGitSyncAction.deleteRemote) {
      removedTargets.add(selection.remoteTarget!);
    }
    return review.verifyReceipt({
      ...selection.request,
      'reviewToken': review.token,
      'applied': true,
      'resultBranch': selection.resultBranch,
      'resultHeadOid': selection.resultHead,
    });
  }
}

class _StashClient extends _Client {
  bool staged = true, unstaged = true, failApply = false;
  bool batchIgnore = false, ignored = false, ignoreEffective = true;
  String stashToken = _token;
  final rows = <Map<String, Object?>>[
    {'oid': 'e' * 40, 'message': 'Existing tracked stash', 'trackedOnly': true},
    {
      'oid': 'f' * 40,
      'message': 'Desktop untracked stash',
      'trackedOnly': false,
    },
  ];
  final reviews = <MobileNestedGitStashSelection>[];
  final applies = <MobileNestedGitStashReview>[];
  final previews = <String>[];
  @override
  bool get supportsNestedGitStash => true;
  @override
  bool get supportsNestedGitStashBatchIgnore => batchIgnore;
  @override
  bool get supportsNestedGitWrites => true;
  @override
  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    statuses.add(gitRoot);
    return MobileNestedGitScope.parse(
      {
        ...scopeJson(root: gitRoot),
        'localBranches': _branchJson(),
        'items': [
          if (staged || unstaged)
            {
              'relativePath': 'note.txt',
              'status': 'modified',
              'staged': staged,
              'unstaged': unstaged,
              'untracked': false,
            },
          if (!ignored)
            {
              'relativePath': 'new.txt',
              'status': 'added',
              'staged': false,
              'unstaged': true,
              'untracked': true,
            },
        ],
      },
      workspaceId,
      gitRoot,
    );
  }

  Map<String, Object?> catalogJson(MobileNestedGitScope scope) => {
    ...MobileNestedGitStashCatalog.request(scope),
    'stashToken': stashToken,
    'branch': scope.branch,
    'headOid': scope.localBranches!.headOid,
    'trackedChanges': staged || unstaged,
    'operationInProgress': false,
    'truncated': false,
    'items': rows.map((row) => Map<String, Object?>.from(row)).toList(),
  };
  @override
  Future<MobileNestedGitStashCatalog> loadNestedGitStashes(
    MobileNestedGitScope scope,
  ) async => MobileNestedGitStashCatalog.parse(catalogJson(scope), scope);

  @override
  Future<MobileGitStashPreview> loadNestedGitStashPreview(
    MobileNestedGitStashCatalog catalog,
    MobileNestedGitStashItem item,
  ) async {
    previews.add(item.oid);
    return catalog.parsePreview({
      ...catalog.previewRequest(item),
      'oid': item.oid,
      'stagedPatch': '@@ -1 +1 @@\n-old\n+staged\n',
      'unstagedPatch': '@@ -1 +1 @@\n-staged\n+working\n',
      'stagedTruncated': false,
      'unstagedTruncated': false,
    }, item);
  }

  @override
  Future<MobileNestedGitStashReview> reviewNestedGitStash(
    MobileNestedGitStashSelection selection,
  ) async {
    reviews.add(selection);
    return MobileNestedGitStashReview.parse({
      ...selection.request,
      'reviewToken': _token,
      'reviewPaths': [selection.path ?? 'note.txt'],
      if (selection.action == MobileNestedGitStashAction.dropBatch)
        'removedOids': <String>[],
      if (selection.action == MobileNestedGitStashAction.ignore)
        'ignorePattern': nestedLiteralIgnorePattern(selection.path!),
      'applied': false,
      'savedOid': null,
    }, selection);
  }

  @override
  Future<String?> applyNestedGitStash(MobileNestedGitStashReview review) async {
    applies.add(review);
    if (failApply) throw StateError('unknown result');
    final selection = review.selection;
    String? saved;
    switch (selection.action) {
      case MobileNestedGitStashAction.save:
        saved = '1' * 40;
        rows.insert(0, {
          'oid': saved,
          'message': selection.message,
          'trackedOnly': true,
        });
        staged = unstaged = false;
      case MobileNestedGitStashAction.apply:
        staged = unstaged = true;
      case MobileNestedGitStashAction.pop:
        staged = unstaged = true;
        rows.removeWhere((row) => row['oid'] == selection.item!.oid);
      case MobileNestedGitStashAction.drop:
        rows.removeWhere((row) => row['oid'] == selection.item!.oid);
      case MobileNestedGitStashAction.discard:
        unstaged = false;
      case MobileNestedGitStashAction.dropBatch:
        rows.removeWhere(
          (row) => selection.batch.any((item) => item.oid == row['oid']),
        );
      case MobileNestedGitStashAction.ignore:
        throw StateError('Use ignore request');
    }
    return review.verifyReceipt({
      ...selection.request,
      'reviewToken': review.token,
      'reviewPaths': review.paths,
      'applied': true,
      'savedOid': saved,
      if (selection.action == MobileNestedGitStashAction.dropBatch)
        'removedOids': selection.batch.map((item) => item.oid).toList(),
    });
  }

  @override
  Future<MobileGitIgnoreResult> applyNestedGitIgnore(
    MobileNestedGitStashReview review,
  ) async {
    applies.add(review);
    if (failApply) throw StateError('unknown result');
    ignored = ignoreEffective;
    return review.verifyIgnoreReceipt({
      ...review.selection.request,
      'reviewToken': review.token,
      'reviewPaths': review.paths,
      'applied': true,
      'savedOid': null,
      'ignorePattern': review.ignorePattern,
      'added': true,
      'ignored': ignored,
    });
  }
}

class _FileHistoryClient extends _HistoryClient {
  final fileOffsets = <int>[];
  final blameOffsets = <int>[];
  Completer<MobileNestedGitBlamePage>? pendingBlame;
  @override
  bool get supportsNestedGitFileHistory => true;

  @override
  Future<MobileNestedGitFileHistoryPage> loadNestedGitFileHistory(
    MobileNestedGitHistoryPage anchor,
    String path, {
    int offset = 0,
  }) async {
    fileOffsets.add(offset);
    return MobileNestedGitFileHistoryPage.parse(
      {
        ...nestedFileInspectionRequest(anchor, path, offset, blame: false),
        'scanned': offset == 0 ? 40 : 1,
        'nextOffset': offset == 0 ? 40 : null,
        'truncated': false,
        'items': [
          if (offset == 40)
            {
              'oid': _HistoryClient.oidFor(40),
              'summary': 'Old file commit',
              'author': 'Nested Author',
              'time': 0,
              'parentCount': 0,
              'firstParent': null,
              'status': 'added',
            },
        ],
      },
      anchor,
      path,
      offset,
    );
  }

  MobileNestedGitBlamePage blamePage(
    MobileNestedGitHistoryPage anchor,
    String path,
    int offset,
  ) => MobileNestedGitBlamePage.parse(
    {
      ...nestedFileInspectionRequest(anchor, path, offset, blame: true),
      'version': 'head',
      'totalLines': 61,
      'nextOffset': offset == 0 ? 60 : null,
      'lines': [
        for (int i = offset; i < (offset == 0 ? 60 : 61); i++)
          {
            'line': i + 1,
            'text': 'committed line ${i + 1}',
            'textTruncated': false,
            'commitId': _head,
            'author': 'Nested Author',
            'summary': 'Pinned commit',
          },
      ],
    },
    anchor,
    path,
    offset,
  );

  @override
  Future<MobileNestedGitBlamePage> loadNestedGitBlame(
    MobileNestedGitHistoryPage anchor,
    String path, {
    int offset = 0,
  }) async {
    blameOffsets.add(offset);
    return pendingBlame?.future ?? blamePage(anchor, path, offset);
  }
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(
  WidgetTester tester,
  _Client client,
  bool Function() current, {
  ValueNotifier<Locale>? language,
}) async {
  final locale = language ?? ValueNotifier<Locale>(const Locale('en'));
  if (language == null) addTearDown(locale.dispose);
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: ValueListenableBuilder<Locale>(
        valueListenable: locale,
        builder: (_, value, _) => MaterialApp(
          locale: value,
          supportedLocales: mobileSupportedLocales,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(1.25)),
            child: child!,
          ),
          home: WorkspaceNestedGitScopeScreen(
            hostId: 'host',
            workspaceId: 'ws',
            workspaceName: 'Workspace',
            gitRoot: 'packages/inner',
            client: client,
            isCurrent: current,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  test('parent gitlink unstage pins committed parent HEAD and leaves child HEAD unchanged', () async {
    final client = _SubmoduleCheckoutClient();
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    expect(MobileNestedGitlinkReview.canReview(scope), isFalse);
    expect(MobileNestedGitlinkReview.canReview(scope, unstage: true), isTrue);
    final review = await client.reviewNestedGitlinkUnstage(scope);
    expect(review.unstage, isTrue);
    expect(review.newGitlinkOid, _commit);
    expect(review.applyRequest['expectedParentHeadOid'], '6' * 40);
    final raw = client.unstageJson(scope);
    expect(
      () => MobileNestedGitlinkReview.parse(
        {
          ...raw,
          'plan': {...review.plan, 'parentHeadOid': '7' * 40},
        },
        scope,
        unstage: true,
      ),
      throwsFormatException,
    );
    expect(
      () => MobileNestedGitlinkReview.parse(
        {
          ...raw,
          'plan': {...review.plan, 'newGitlinkOid': _head},
        },
        scope,
        unstage: true,
      ),
      throwsFormatException,
    );
    await client.applyNestedGitlink(review);
    final fresh = await client.loadNestedGitScope('ws', 'packages/inner');
    expect(fresh.gitlinkOid, _commit);
    expect(fresh.localBranches!.headOid, _head);
    expect(MobileNestedGitlinkReview.canReview(fresh, unstage: true), isFalse);
    expect(MobileNestedSubmoduleCheckoutReview.canReview(fresh), isTrue);
  });

  test('recorded checkout review and receipt bind detached target and exact file paths', () async {
    final client = _SubmoduleCheckoutClient()..unstageStaged = false;
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    final review = await client.reviewNestedSubmoduleCheckout(scope);
    expect(review.targetOid, _commit);
    expect(review.previousHeadOid, _head);
    expect(review.retainedRef, 'refs/heads/mobile/saved');
    final raw = client.checkoutJson(scope);
    expect(
      () => MobileNestedSubmoduleCheckoutReview.parse({
        ...raw,
        'plan': {...review.plan, 'targetOid': _head},
      }, scope),
      throwsFormatException,
    );
    expect(
      () => review.verifyReceipt({
        ...raw,
        'applied': true,
        'newInspectionToken': 'a' * 64,
        'plan': {...review.plan, 'changes': []},
      }),
      throwsFormatException,
    );
    expect(
      () => review.verifyReceipt({
        ...raw,
        'applied': true,
        'newInspectionToken': scope.inspectionToken,
      }),
      throwsFormatException,
    );
    await client.applyNestedSubmoduleCheckout(review);
    final fresh = await client.loadNestedGitScope('ws', 'packages/inner');
    expect(fresh.localBranches!.headOid, _commit);
    expect(fresh.gitlinkOid, _commit);
    expect(fresh.detachedHead, isTrue);
    expect(MobileNestedSubmoduleCheckoutReview.canReview(fresh), isFalse);
  });

  testWidgets(
    'submodule unstage and recorded checkout have independent confirmations',
    (tester) async {
      final client = _SubmoduleCheckoutClient();
      await _mount(tester, client, () => true);
      final unstage = find.byKey(const ValueKey('nested-gitlink-unstage'));
      await tester.ensureVisible(unstage);
      await tester.tap(unstage);
      await tester.pumpAndSettle();
      expect(find.text('Unstage parent gitlink?'), findsOneWidget);
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-gitlink-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.single.unstage, isTrue);
      expect(client.childHead, _head);
      final checkout = find.byKey(const ValueKey('nested-submodule-checkout'));
      await tester.ensureVisible(checkout);
      await tester.pumpAndSettle();
      await tester.tap(checkout);
      await tester.pumpAndSettle();
      expect(find.text('Checkout recorded commit?'), findsOneWidget);
      expect(client.checkoutApplies, isEmpty);
      await tester.tap(
        find.byKey(const ValueKey('nested-submodule-checkout-confirm')),
      );
      await tester.pumpAndSettle();
      expect(client.checkoutApplies.single.targetOid, _commit);
      expect(client.childHead, _commit);
      expect(
        find.byKey(const ValueKey('nested-submodule-checkout')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'dirty, unsupported or retired Host cannot perform recorded submodule checkout',
    (tester) async {
      final client = _SubmoduleCheckoutClient()
        ..unstageStaged = false
        ..dirty = true
        ..checkoutEnabled = false;
      var current = true;
      await _mount(tester, client, () => current);
      expect(
        find.byKey(const ValueKey('nested-submodule-checkout')),
        findsNothing,
      );
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      client.checkoutEnabled = true;
      await _mount(tester, client, () => current);
      final checkout = find.byKey(const ValueKey('nested-submodule-checkout'));
      expect(tester.widget<OutlinedButton>(checkout).onPressed, isNull);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      client.dirty = false;
      await _mount(tester, client, () => current);
      await tester.ensureVisible(checkout);
      await tester.tap(checkout);
      await tester.pumpAndSettle();
      expect(find.text('Checkout recorded commit?'), findsOneWidget);
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(
        find.byKey(const ValueKey('nested-submodule-checkout-confirm')),
      );
      await tester.pumpAndSettle();
      expect(client.checkoutApplies, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  test('parent gitlink review and receipt bind the exact parent, path and checkout', () async {
    final client = _GitlinkClient();
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    expect(MobileNestedGitlinkReview.canReview(scope), isTrue);
    final review = await client.reviewNestedGitlink(scope);
    expect(review.previousGitlinkOid, _commit);
    expect(review.newGitlinkOid, _head);
    expect(review.parentRoot, '');
    expect(review.relativePath, 'packages/inner');
    expect(review.applyRequest['confirmed'], true);
    final raw = client.gitlinkJson(scope);
    expect(
      () => MobileNestedGitlinkReview.parse({
        ...raw,
        'plan': {...review.plan, 'relativePath': 'other'},
      }, scope),
      throwsFormatException,
    );
    expect(
      () => MobileNestedGitlinkReview.parse({
        ...raw,
        'plan': {...review.plan, 'newGitlinkOid': _commit},
      }, scope),
      throwsFormatException,
    );
    expect(
      () => review.verifyReceipt({
        ...raw,
        'applied': true,
        'newInspectionToken': scope.inspectionToken,
      }),
      throwsFormatException,
    );
    expect(
      () => review.verifyReceipt({
        ...raw,
        'applied': true,
        'newInspectionToken': '9' * 64,
        'plan': {...review.plan, 'parentRoot': 'other'},
      }),
      throwsFormatException,
    );
    expect(await client.applyNestedGitlink(review), '9' * 64);
    final fresh = await client.loadNestedGitScope('ws', 'packages/inner');
    expect(MobileNestedGitlinkReview.canReview(fresh), isFalse);
    final worktree = await _GitlinkClient(submodule: false)
        .loadNestedGitScope('ws', 'packages/inner');
    expect(MobileNestedGitlinkReview.canReview(worktree), isFalse);
  });

  testWidgets(
    'submodule parent gitlink has separate confirmation and refreshes recorded commit',
    (tester) async {
      final client = _GitlinkClient();
      await _mount(tester, client, () => true);
      final button = find.byKey(const ValueKey('nested-gitlink-stage'));
      expect(button, findsOneWidget);
      await tester.ensureVisible(button);
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(find.text('Stage parent gitlink?'), findsOneWidget);
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-gitlink-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.single.newGitlinkOid, _head);
      expect(find.textContaining('Matches checkout'), findsOneWidget);
      expect(button, findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'parent gitlink confirmation retires on Host switch and old Host hides action',
    (tester) async {
      final client = _GitlinkClient()..gitlinkEnabled = false;
      var current = true;
      await _mount(tester, client, () => current);
      final button = find.byKey(const ValueKey('nested-gitlink-stage'));
      expect(button, findsNothing);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      client.gitlinkEnabled = true;
      await _mount(tester, client, () => current);
      await tester.ensureVisible(button);
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(find.text('Stage parent gitlink?'), findsOneWidget);
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(find.byKey(const ValueKey('nested-gitlink-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'unknown parent gitlink result disables repeated mutation until refresh',
    (tester) async {
      final client = _GitlinkClient()..failApply = true;
      await _mount(tester, client, () => true);
      final button = find.byKey(const ValueKey('nested-gitlink-stage'));
      await tester.ensureVisible(button);
      await tester.tap(button);
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-gitlink-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.length, 1);
      expect(
        find.textContaining('Parent gitlink result unconfirmed'),
        findsOneWidget,
      );
      expect(tester.widget<OutlinedButton>(button).onPressed, isNull);
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'linked staged review pins checkout, branch, HEAD and inspection identity',
    () async {
      final client = _LinkedWriteClient();
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      expect(scope.canStage, isTrue);
      expect(scope.canCommit, isTrue);
      expect(scope.writeAnchor['expectedBranch'], 'linked/mobile');
      expect(scope.writeAnchor['expectedHeadOid'], _head);
      final review = await client.reviewNestedGitStage(scope, [
        'note.txt',
      ], true);
      expect(
        () => review.verifyApplied({
          ...client.stageJson(scope, ['note.txt'], true, applied: true),
          'inspectionToken': '9' * 64,
        }),
        throwsFormatException,
      );
      final preview = await client.loadNestedGitCommitPreview(scope);
      expect(
        () => preview.verifyCommit({
          ..._receiptJson(preview),
          'inspectionToken': '9' * 64,
        }),
        throwsFormatException,
      );
      final detached = await _LinkedWriteClient(submodule: true)
          .loadNestedGitScope('ws', 'packages/inner');
      expect(detached.canStage, isTrue);
      expect(detached.canCommit, isFalse);
      expect(detached.writeAnchor['expectedBranch'], isNull);
      expect(
        () => MobileNestedGitCommitPreview.parse({
          ..._previewJson(detached),
          'inspectionToken': detached.inspectionToken,
        }, detached),
        throwsFormatException,
      );
    },
  );

  testWidgets('linked worktree stages and commits only selected checkout', (
    tester,
  ) async {
    final client = _LinkedWriteClient();
    await _mount(tester, client, () => true);
    expect(find.text('Linked worktree · Scoped changes'), findsOneWidget);
    final stage = find.byKey(const ValueKey('nested-stage-unstaged-note.txt'));
    await tester.scrollUntilVisible(
      stage,
      120,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.ensureVisible(stage);
    await tester.pumpAndSettle();
    await tester.tap(stage);
    await tester.pumpAndSettle();
    expect(find.text('Stage selected files?'), findsOneWidget);
    expect(client.stageApplies, isEmpty);
    await tester.tap(find.widgetWithText(FilledButton, 'Stage'));
    await tester.pumpAndSettle();
    expect(client.stageApplies.single.scope.gitRoot, 'packages/inner');
    expect(client.stageApplies.single.scope.inspectionToken, '8' * 64);
    final commit = find.byKey(const ValueKey('nested-git-commit'));
    await tester.scrollUntilVisible(
      commit,
      120,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.ensureVisible(commit);
    await tester.pumpAndSettle();
    await tester.tap(commit);
    await tester.pumpAndSettle();
    final message = find.byKey(const ValueKey('nested-commit-message'));
    await tester.ensureVisible(message);
    await tester.enterText(message, 'Linked commit');
    await tester.pumpAndSettle();
    final confirm = find.byKey(const ValueKey('nested-commit-confirm'));
    await tester.ensureVisible(confirm);
    await tester.tap(confirm);
    await tester.pumpAndSettle();
    expect(find.text('Commit nested staged changes?'), findsOneWidget);
    expect(client.commitApplies, isEmpty);
    await tester.tap(find.widgetWithText(FilledButton, 'Commit'));
    await tester.pumpAndSettle();
    expect(client.commitApplies.single.scope.branch, 'linked/mobile');
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'detached submodule can unstage but cannot commit or manage shared refs',
    (tester) async {
      final client = _LinkedWriteClient(submodule: true);
      await _mount(tester, client, () => true);
      final unstage = find.byKey(
        const ValueKey('nested-stage-staged-note.txt'),
      );
      await tester.ensureVisible(unstage);
      await tester.tap(unstage);
      await tester.pumpAndSettle();
      expect(find.text('Unstage selected files?'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Unstage'));
      await tester.pumpAndSettle();
      expect(client.stageApplies.single.branch, isNull);
      expect(client.stageApplies.single.stage, isFalse);
      for (final key in [
        'nested-git-commit',
        'nested-git-branches',
        'nested-git-remotes',
        'nested-git-stashes',
        'nested-git-integration',
        'nested-git-tags',
      ]) {
        expect(find.byKey(ValueKey(key)), findsNothing);
      }
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'linked metadata is pinned and cannot authorize independent Git mutations',
    () async {
      final client = _LinkedReadClient();
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      expect(scope.kind, MobileNestedGitKind.linkedWorktree);
      expect(scope.readOnly, isTrue);
      expect(scope.metadataOwner, '');
      expect(scope.inspectionToken, '8' * 64);
      expect(validNestedGitStageSelection(scope, ['note.txt'], true), isFalse);
      expect(
        validNestedBranchAction(
          scope,
          scope.localBranches!.items.single,
          MobileNestedGitBranchAction.create,
          'new-branch',
        ),
        isFalse,
      );
      expect(
        () => MobileNestedGitCommitPreview.parse({
          'workspaceId': 'ws',
          'gitRoot': 'packages/inner',
          'branch': scope.branch,
          'headOid': _head,
          'indexTreeOid': _tree,
          'paths': ['note.txt'],
          'stagedFiles': 1,
          'reviewToken': _token,
        }, scope),
        throwsFormatException,
      );
      expect(
        () => parseNestedGitPatch(
          patchJson(),
          scope,
          'note.txt',
          MobileGitDiffArea.staged,
        ),
        throwsFormatException,
      );
      expect(
        () => MobileNestedGitScope.parse(
          {
            ...client.linkedJson('packages/inner'),
            'metadataOwner': 'packages/inner',
          },
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
      expect(
        () => MobileNestedGitScope.parse(
          {...client.linkedJson('packages/inner'), 'inspectionToken': null},
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
      final history = await client.loadNestedGitHistory(scope);
      final req = MobileNestedGitHistoryPage.request(scope, 0, null);
      expect(req['inspectionToken'], scope.inspectionToken);
      final revision = MobileNestedGitRevisionSelection.commit(
        history,
        history.items.first,
      );
      expect(revision.request['inspectionToken'], scope.inspectionToken);
      expect(
        (await client.loadNestedGitRevision(revision)).items.single.path,
        'note.txt',
      );
    },
  );

  test(
    'submodule requires a valid recorded gitlink and owning ancestor',
    () async {
      final client = _LinkedReadClient(submodule: true);
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      expect(scope.kind, MobileNestedGitKind.submodule);
      expect(scope.detachedHead, isTrue);
      expect(scope.gitlinkOid, _commit);
      expect(scope.gitlinkOid, isNot(scope.localBranches!.headOid));
      final matching = await _LinkedReadClient(
        submodule: true,
        recordedMatches: true,
      ).loadNestedGitScope('ws', 'packages/inner');
      expect(matching.gitlinkOid, matching.localBranches!.headOid);
      expect(
        () => MobileNestedGitScope.parse(
          {...client.linkedJson('packages/inner'), 'gitlinkOid': null},
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
      expect(
        () => MobileNestedGitScope.parse(
          {...client.linkedJson('packages/inner'), 'metadataOwner': 'other'},
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
      expect(
        () => MobileNestedGitScope.parse(
          {...client.linkedJson('packages/inner'), 'rootKind': 'independent'},
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
    },
  );

  testWidgets(
    'linked worktree scope has working diff and history but no write controls',
    (tester) async {
      final client = _LinkedReadClient();
      await _mount(tester, client, () => true);
      expect(find.text('Linked worktree · Read-only'), findsOneWidget);
      expect(find.text('Metadata owner: /'), findsOneWidget);
      for (final key in [
        'nested-git-branches',
        'nested-git-integration',
        'nested-git-remotes',
        'nested-git-tags',
        'nested-git-stashes',
        'nested-git-commit',
        'nested-stage-staged-note.txt',
        'nested-stage-unstaged-note.txt',
        'nested-discard-note.txt',
      ]) {
        expect(find.byKey(ValueKey(key)), findsNothing);
      }
      final staged = find.byKey(const ValueKey('nested-git-staged-note.txt'));
      await tester.ensureVisible(staged);
      await tester.tap(staged);
      await tester.pumpAndSettle();
      expect(client.patches.single, (
        'packages/inner',
        'note.txt',
        MobileGitDiffArea.staged,
      ));
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      final history = find.byKey(const ValueKey('nested-git-history'));
      await tester.ensureVisible(history);
      await tester.tap(history);
      await tester.pumpAndSettle();
      expect(find.text('History of linked/mobile'), findsOneWidget);
      await tester.tap(find.byKey(ValueKey('nested-history-$_head')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-revision-note.txt')));
      await tester.pumpAndSettle();
      expect(client.revisions.single.request['inspectionToken'], '8' * 64);
      expect(client.revisionPaths, ['note.txt']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('detached submodule shows recorded and actual commit mismatch', (
    tester,
  ) async {
    final client = _LinkedReadClient(submodule: true);
    await _mount(tester, client, () => true);
    expect(find.text('Git submodule · Read-only'), findsOneWidget);
    expect(find.text('Detached HEAD'), findsOneWidget);
    expect(find.textContaining('Checkout differs'), findsOneWidget);
    expect(find.byKey(const ValueKey('nested-git-commit')), findsNothing);
    expect(find.byKey(const ValueKey('nested-git-history')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  test(
    'remote tag review pins objects and never overwrites mismatched tags',
    () async {
      final client = _RemoteTagClient();
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final anchor = await client.loadNestedGitHistory(scope);
      final catalog = await client.loadNestedGitRemoteTags(anchor, 'origin');
      final mismatch = catalog.rows.firstWhere(
        (row) => row.name == 'release/v2',
      );
      expect(mismatch.matches, isFalse);
      expect(catalog.canFetch(mismatch), isFalse);
      expect(catalog.canPush(mismatch), isFalse);
      expect(catalog.canDelete(mismatch), isTrue);
      final fetch = MobileNestedRemoteTagSelection.select(
        catalog,
        MobileNestedRemoteTagAction.fetchTags,
      )!;
      expect(fetch.changes.map((row) => row['name']), [
        'release/v3',
        'release/v4',
      ]);
      final review = await client.reviewNestedGitRemoteTag(fetch);
      final raw = client.remoteReviewJson(fetch);
      expect(
        () =>
            review.verifyReceipt({...raw, 'applied': true, 'remote': 'other'}),
        throwsFormatException,
      );
      expect(
        () => MobileNestedRemoteTagReview.parse({
          ...raw,
          'plan': {
            'action': 'fetchTags',
            'changes': [
              {'name': 'release/v2', 'oldOid': null, 'newOid': 'f' * 40},
            ],
          },
        }, fetch),
        throwsFormatException,
      );
      await client.applyNestedGitRemoteTag(review);
      expect(
        client.tags.firstWhere((row) => row['name'] == 'release/v2')['oid'],
        'e' * 40,
      );
      final refreshed = await client.loadNestedGitRemoteTags(anchor, 'origin');
      expect(refreshed.fetchable, isEmpty);
      final local = refreshed.rows.firstWhere(
        (row) => row.name == 'release/v1',
      );
      final push = MobileNestedRemoteTagSelection.select(
        refreshed,
        MobileNestedRemoteTagAction.pushTag,
        local,
      )!;
      await client.applyNestedGitRemoteTag(
        await client.reviewNestedGitRemoteTag(push),
      );
      final pushed = await client.loadNestedGitRemoteTags(anchor, 'origin');
      final same = pushed.rows.firstWhere((row) => row.name == 'release/v1');
      expect(same.matches, isTrue);
      final delete = MobileNestedRemoteTagSelection.select(
        pushed,
        MobileNestedRemoteTagAction.deleteRemoteTag,
        same,
      )!;
      expect(delete.request['remoteOid'], same.local!.oid);
      await client.applyNestedGitRemoteTag(
        await client.reviewNestedGitRemoteTag(delete),
      );
      expect(client.remoteTags.containsKey('release/v1'), isFalse);
      expect(client.tags.any((row) => row['name'] == 'release/v1'), isTrue);
    },
  );

  testWidgets(
    'remote tag screen fetches missing tags only and blocks unconfirmed push retry',
    (tester) async {
      final client = _RemoteTagClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-tags')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-tag-remote')));
      await tester.pumpAndSettle();
      final fetch = find.byKey(const ValueKey('nested-remote-tag-fetch-all'));
      await tester.ensureVisible(fetch);
      await tester.tap(fetch);
      await tester.pumpAndSettle();
      expect(find.text('Confirm Fetch missing tags?'), findsOneWidget);
      expect(client.remoteApplies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-remote-tag-confirm')));
      await tester.pumpAndSettle();
      expect(client.remoteApplies.single.selection.changes.length, 2);
      final push = find.byKey(
        const ValueKey('nested-remote-tag-push-release/v1'),
      );
      await tester.scrollUntilVisible(
        push,
        120,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.tap(push);
      await tester.pumpAndSettle();
      client.failApply = true;
      await tester.tap(find.byKey(const ValueKey('nested-remote-tag-confirm')));
      await tester.pumpAndSettle();
      expect(client.remoteApplies.length, 2);
      expect(
        find.textContaining('Remote tag result unconfirmed'),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('nested-remote-tag-push-release/v1')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'remote tag delete confirmation is retired with Host and old Host hides entry',
    (tester) async {
      final client = _RemoteTagClient()..remoteTagsEnabled = false;
      var current = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-tags')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('nested-tag-remote')), findsNothing);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      client.remoteTagsEnabled = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-tags')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-tag-remote')));
      await tester.pumpAndSettle();
      final delete = find.byKey(
        const ValueKey('nested-remote-tag-delete-release/v2'),
      );
      await tester.scrollUntilVisible(
        delete,
        120,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.ensureVisible(delete);
      await tester.pumpAndSettle();
      await tester.tap(delete);
      await tester.pumpAndSettle();
      expect(find.text('Confirm Delete remote tag?'), findsOneWidget);
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(find.byKey(const ValueKey('nested-remote-tag-confirm')));
      await tester.pumpAndSettle();
      expect(client.remoteApplies, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  test('remote integration targets preserve explicit namespace and support only merge and rebase', () async {
    final client = _RemoteIntegrationClient()..conflict = false;
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    final anchor = await client.loadNestedGitHistory(scope);
    final catalog = await client.loadNestedGitIntegration(anchor);
    final remote = catalog.targets.firstWhere(
      (t) => t.isRemote && t.branch == 'topic/feature',
    );
    final local = catalog.targets.firstWhere(
      (t) => !t.isRemote && t.branch == 'topic/feature',
    );
    expect(remote.oid, isNot(local.oid));
    final merge = MobileNestedIntegrationSelection.select(
      catalog,
      MobileNestedIntegrationAction.merge,
      remote,
    )!;
    expect(merge.request['sourceRemote'], true);
    expect(merge.request['sourceBranch'], 'topic/feature');
    expect(
      MobileNestedIntegrationSelection.select(
        catalog,
        MobileNestedIntegrationAction.resetHard,
        remote,
      ),
      isNull,
    );
    expect(
      MobileNestedIntegrationSelection.select(
        catalog,
        MobileNestedIntegrationAction.cherryPick,
        remote,
      ),
      isNull,
    );
    final rebase = MobileNestedIntegrationSelection.select(
      catalog,
      MobileNestedIntegrationAction.rebase,
      remote,
    )!;
    final review = await client.reviewNestedGitIntegration(rebase);
    expect(review.rewrite!.baseOid, remote.oid);
    expect(
      () => review.verifyReceipt({
        ...client.reviewJson(rebase),
        'applied': true,
        'resultHeadOid': review.rewrite!.newHeadOid,
        'sourceRemote': false,
      }),
      throwsFormatException,
    );
    client.remoteComplete = false;
    final incomplete = await client.loadNestedGitIntegration(anchor);
    expect(incomplete.targets.where((t) => t.isRemote), isEmpty);
  });

  testWidgets(
    'remote tracking merge is separately selected and explicitly confirmed',
    (tester) async {
      final client = _RemoteIntegrationClient()
        ..conflict = false
        ..remoteIntegrationEnabled = false;
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(
          const ValueKey('nested-integrate-target-remote-origin/topic/feature'),
        ),
        findsNothing,
      );
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      client.remoteIntegrationEnabled = true;
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
      await tester.pumpAndSettle();
      final target = find.byKey(
        const ValueKey('nested-integrate-target-remote-origin/topic/feature'),
      );
      await tester.scrollUntilVisible(
        target,
        120,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.tap(target);
      await tester.pumpAndSettle();
      final review = find.byKey(const ValueKey('nested-integrate-review'));
      await tester.scrollUntilVisible(
        review,
        -120,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.tap(review);
      await tester.pumpAndSettle();
      final apply = find.byKey(const ValueKey('nested-integrate-apply'));
      await tester.ensureVisible(apply);
      await tester.tap(apply);
      await tester.pumpAndSettle();
      expect(
        find.text('Remote tracking: origin/topic/feature'),
        findsOneWidget,
      );
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-integrate-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.single.selection.target.isRemote, isTrue);
      expect(client.head, '7' * 40);
      expect(tester.takeException(), isNull);
    },
  );

  test('nested reset models distinguish index and working preservation and pin exact HEAD', () async {
    final client = _RewriteClient()..dirty = true;
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    final anchor = await client.loadNestedGitHistory(scope);
    final catalog = await client.loadNestedGitIntegration(anchor);
    final target = catalog.targets.firstWhere(
      (t) => t.oid == _head && t.branch == null,
    );
    expect(catalog.canReset, isTrue);
    expect(
      MobileNestedIntegrationSelection.select(
        catalog,
        MobileNestedIntegrationAction.resetHard,
        target,
      ),
      isNull,
    );
    expect(
      MobileNestedIntegrationSelection.select(
        catalog,
        MobileNestedIntegrationAction.rebase,
        target,
      ),
      isNull,
    );
    final mixed = MobileNestedIntegrationSelection.select(
      catalog,
      MobileNestedIntegrationAction.resetMixed,
      target,
    )!;
    final review = await client.reviewNestedGitIntegration(mixed);
    expect(review.rewrite!.preservesWorkingFiles, isTrue);
    expect(review.rewrite!.preservesIndex, isFalse);
    expect(review.rewrite!.indexChanges.single.path, 'note.txt');
    final raw = client.reviewJson(mixed);
    expect(
      () => review.verifyReceipt({
        ...raw,
        'applied': true,
        'resultHeadOid': _commit,
      }),
      throwsFormatException,
    );
    expect(
      review.verifyReceipt({...raw, 'applied': true, 'resultHeadOid': _head}),
      _head,
    );
  });

  test('nested rebase and drop commit validate replay identity and refuse conflicts', () async {
    final client = _RewriteClient();
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    final anchor = await client.loadNestedGitHistory(scope);
    final catalog = await client.loadNestedGitIntegration(anchor);
    final target = catalog.targets.firstWhere(
      (t) => t.branch == 'topic/feature',
    );
    expect(
      MobileNestedIntegrationSelection.select(
        catalog,
        MobileNestedIntegrationAction.dropCommit,
        target,
      ),
      isNull,
    );
    final rebase = MobileNestedIntegrationSelection.select(
      catalog,
      MobileNestedIntegrationAction.rebase,
      target,
    )!;
    final ready = await client.reviewNestedGitIntegration(rebase);
    expect(ready.rewrite!.replayed.single.oldOid, _head);
    expect(ready.rewrite!.newHeadOid, '9' * 40);
    final raw = client.reviewJson(rebase);
    final plan = Map<String, Object?>.of(raw['plan'] as Map<String, Object?>);
    plan['rewrite'] = {...(plan['rewrite'] as Map), 'newHeadOid': _commit};
    expect(
      () => MobileNestedIntegrationReview.parse({...raw, 'plan': plan}, rebase),
      throwsFormatException,
    );
    client.blocked = true;
    final blocked = await client.reviewNestedGitIntegration(rebase);
    expect(blocked.canApply, isFalse);
    expect(blocked.rewrite!.blockedPaths, ['note.txt']);
    expect(() => blocked.applyRequest, throwsStateError);
    final dropTarget = catalog.targets.firstWhere(
      (t) => t.branch == null && t.oid == _head,
    );
    final drop = MobileNestedIntegrationSelection.select(
      catalog,
      MobileNestedIntegrationAction.dropCommit,
      dropTarget,
    )!;
    final dropReview = await client.reviewNestedGitIntegration(drop);
    expect(dropReview.rewrite!.baseOid, '1' * 40);
    expect(dropReview.rewrite!.droppedOid, _head);
  });

  testWidgets(
    'nested mixed reset can review dirty state and confirms preserving working files',
    (tester) async {
      final client = _RewriteClient()..dirty = true;
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-integrate-action')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Reset (Mixed)').last);
      await tester.pumpAndSettle();
      final target = find.byKey(ValueKey('nested-integrate-target-$_head'));
      await tester.scrollUntilVisible(
        target,
        120,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.pumpAndSettle();
      await tester.tap(target);
      await tester.pumpAndSettle();
      final review = find.byKey(const ValueKey('nested-integrate-review'));
      await tester.scrollUntilVisible(
        review,
        -120,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.pumpAndSettle();
      await tester.tap(review);
      await tester.pumpAndSettle();
      expect(find.text('Working files preserved'), findsOneWidget);
      final apply = find.byKey(const ValueKey('nested-integrate-apply'));
      await tester.ensureVisible(apply);
      await tester.pumpAndSettle();
      await tester.tap(apply);
      await tester.pumpAndSettle();
      expect(find.text('Confirm Reset (Mixed)?'), findsOneWidget);
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-integrate-confirm')));
      await tester.pumpAndSettle();
      expect(
        client.applies.single.selection.action,
        MobileNestedIntegrationAction.resetMixed,
      );
      expect(client.head, _head);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested rewrite blocked replay is read only and old Host hides new actions',
    (tester) async {
      final client = _RewriteClient()..rewriteEnabled = false;
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-integrate-action')));
      await tester.pumpAndSettle();
      expect(find.text('Reset (Soft)'), findsNothing);
      expect(find.text('Rebase'), findsNothing);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      client.rewriteEnabled = true;
      client.blocked = true;
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-integrate-action')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Rebase').last);
      await tester.pumpAndSettle();
      final target = find.byKey(
        const ValueKey('nested-integrate-target-topic/feature'),
      );
      await tester.ensureVisible(target);
      await tester.tap(target);
      await tester.pumpAndSettle();
      final review = find.byKey(const ValueKey('nested-integrate-review'));
      await tester.ensureVisible(review);
      await tester.tap(review);
      await tester.pumpAndSettle();
      expect(find.text('History rewrite blocked'), findsOneWidget);
      expect(find.text('note.txt'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('nested-integrate-apply')),
        findsNothing,
      );
      expect(client.applies, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'nested manual integration requires exact reviewed UTF-8 text',
    () async {
      final client = _IntegrationClient()..recovery = true;
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final anchor = await client.loadNestedGitHistory(scope);
      final catalog = await client.loadNestedGitIntegration(anchor);
      final selection = MobileNestedIntegrationSelection.select(
        catalog,
        MobileNestedIntegrationAction.merge,
        catalog.targets.first,
      )!;
      final review = await client.reviewNestedGitIntegration(selection);
      expect(review.conflicts.single.manualEditable, isTrue);
      expect(
        () => review.resolve({'note.txt': MobileNestedConflictChoice.manual}),
        throwsFormatException,
      );
      expect(
        () => review.resolve(
          {'note.txt': MobileNestedConflictChoice.manual},
          manualContents: {'note.txt': 'x' * 16385},
        ),
        throwsFormatException,
      );
      final resolved = review.resolve(
        {'note.txt': MobileNestedConflictChoice.manual},
        manualContents: {'note.txt': 'combined\n'},
      );
      expect(resolved.request['resolutions'], [
        {'path': 'note.txt', 'choice': 'manual', 'content': 'combined\n'},
      ]);
      final ready = await client.reviewNestedGitIntegration(resolved);
      expect(ready.canApply, isTrue);
      final raw = client.reviewJson(resolved);
      final plan = Map<String, Object?>.of(raw['plan'] as Map<String, Object?>);
      final conflicts = plan['conflicts'] as List;
      plan['conflicts'] = [
        {...(conflicts.single as Map), 'content': 'different'},
      ];
      expect(
        () => MobileNestedIntegrationReview.parse({
          ...raw,
          'plan': plan,
        }, resolved),
        throwsFormatException,
      );
    },
  );

  test(
    'recovery review binds working digest, operation and exact staged content',
    () async {
      final client = _RecoveryClient();
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final anchor = await client.loadNestedGitHistory(scope);
      final state = await client.loadNestedGitRecovery(anchor);
      final conflict = state.snapshot.conflicts.single;
      expect(
        MobileNestedRecoverySelection.continueOperation(state, 'finish'),
        isNull,
      );
      expect(
        MobileNestedRecoverySelection.resolve(
          state,
          conflict,
          MobileNestedConflictChoice.manual,
          content: 'a\u0000b',
        ),
        isNull,
      );
      final selection = MobileNestedRecoverySelection.resolve(
        state,
        conflict,
        MobileNestedConflictChoice.manual,
        content: 'manual\n',
      )!;
      final raw = client.recoveryJson(selection);
      expect(
        () => MobileNestedRecoveryReview.parse({
          ...raw,
          'plan': {...selection.plan, 'workingSha256': '9' * 64},
        }, selection),
        throwsFormatException,
      );
      final review = await client.reviewNestedGitRecovery(selection);
      expect(review.applyRequest['confirmed'], isTrue);
      expect(
        () => review.verifyReceipt({...raw, 'applied': true}),
        throwsFormatException,
      );
      final receipt = await client.applyNestedGitRecovery(review);
      expect(receipt.snapshot.canContinue, isTrue);
      expect(receipt.snapshot.conflicts, isEmpty);
    },
  );

  testWidgets('manual conflict draft must be reviewed again before applying', (
    tester,
  ) async {
    final client = _IntegrationClient()..recovery = true;
    await _mount(tester, client, () => true);
    await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(const ValueKey('nested-integrate-target-topic/feature')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('nested-integrate-review')));
    await tester.pumpAndSettle();
    final manual = find.byKey(
      const ValueKey('nested-integrate-manual-note.txt'),
    );
    await tester.ensureVisible(manual);
    await tester.pumpAndSettle();
    await tester.tap(manual);
    await tester.pumpAndSettle();
    await tester.enterText(
      find.byKey(const ValueKey('nested-conflict-editor-text')),
      'both sides\n',
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('nested-conflict-editor-save')));
    await tester.pumpAndSettle();
    expect(client.applies, isEmpty);
    expect(find.byKey(const ValueKey('nested-integrate-apply')), findsNothing);
    final review = find.byKey(
      const ValueKey('nested-integrate-review-resolutions'),
    );
    await tester.ensureVisible(review);
    await tester.pumpAndSettle();
    await tester.tap(review);
    await tester.pumpAndSettle();
    expect(client.reviews.last.manualContents, {'note.txt': 'both sides\n'});
    expect(
      find.byKey(const ValueKey('nested-integrate-apply')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'existing merge can edit stage and continue after separate confirmations',
    (tester) async {
      final client = _RecoveryClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-integrate-recovery')));
      await tester.pumpAndSettle();
      expect(find.text('1 unresolved conflicts'), findsOneWidget);
      final edit = find.byKey(const ValueKey('nested-recovery-edit-note.txt'));
      await tester.ensureVisible(edit);
      await tester.pumpAndSettle();
      await tester.tap(edit);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('nested-conflict-editor-text')),
        'resolved\n',
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-conflict-editor-save')),
      );
      await tester.pumpAndSettle();
      expect(find.text('Resolve and stage file?'), findsOneWidget);
      expect(client.recoveryApplies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-recovery-confirm')));
      await tester.pumpAndSettle();
      expect(client.recoveryApplies.single.selection.content, 'resolved\n');
      final continueButton = find.byKey(
        const ValueKey('nested-recovery-continue'),
      );
      await tester.ensureVisible(continueButton);
      await tester.pumpAndSettle();
      await tester.tap(continueButton);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('nested-recovery-message')),
        'Finish recovery',
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-recovery-review-continue')),
      );
      await tester.pumpAndSettle();
      expect(find.text('Continue Merge?'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('nested-recovery-confirm')));
      await tester.pumpAndSettle();
      expect(client.recoveryApplies.last.selection.message, 'Finish recovery');
      expect(client.head, '9' * 40);
      expect(find.text('Operation completed.'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('recovery abort confirmation cannot apply after Host changes', (
    tester,
  ) async {
    final client = _RecoveryClient();
    var current = true;
    await _mount(tester, client, () => current);
    await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('nested-integrate-recovery')));
    await tester.pumpAndSettle();
    final abort = find.byKey(const ValueKey('nested-recovery-abort'));
    await tester.ensureVisible(abort);
    await tester.pumpAndSettle();
    await tester.tap(abort);
    await tester.pumpAndSettle();
    expect(find.text('Abort Merge?'), findsOneWidget);
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.byKey(const ValueKey('nested-recovery-confirm')));
    await tester.pumpAndSettle();
    expect(client.recoveryApplies, isEmpty);
    expect(tester.takeException(), isNull);
  });

  test(
    'nested integration binds exact target, mainline and resolved tree receipt',
    () async {
      final client = _IntegrationClient();
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final anchor = await client.loadNestedGitHistory(scope);
      final raw = client.catalogJson(anchor);
      final catalog = MobileNestedIntegrationCatalog.parse(raw, anchor);
      expect(
        () => MobileNestedIntegrationCatalog.parse({
          ...raw,
          'gitRoot': 'outer',
        }, anchor),
        throwsFormatException,
      );
      final mergeTarget = catalog.targets.firstWhere(
        (t) => t.branch == 'topic/merge',
      );
      expect(
        MobileNestedIntegrationSelection.select(
          catalog,
          MobileNestedIntegrationAction.cherryPick,
          mergeTarget,
        ),
        isNull,
      );
      expect(
        MobileNestedIntegrationSelection.select(
          catalog,
          MobileNestedIntegrationAction.cherryPick,
          mergeTarget,
          mainline: 3,
        ),
        isNull,
      );
      final selection = MobileNestedIntegrationSelection.select(
        catalog,
        MobileNestedIntegrationAction.cherryPick,
        mergeTarget,
        mainline: 2,
      )!;
      final review = await client.reviewNestedGitIntegration(selection);
      expect(review.canApply, isFalse);
      expect(() => review.applyRequest, throwsStateError);
      expect(
        () => review.resolve({'other.txt': MobileNestedConflictChoice.ours}),
        throwsFormatException,
      );
      final resolved = review.resolve({
        'note.txt': MobileNestedConflictChoice.theirs,
      });
      final ready = await client.reviewNestedGitIntegration(resolved);
      expect(ready.canApply, isTrue);
      expect(ready.applyRequest['mainline'], 2);
      expect(ready.applyRequest['resolutions'], [
        {'path': 'note.txt', 'choice': 'theirs'},
      ]);
      final receipt = client.reviewJson(resolved);
      expect(
        () => ready.verifyReceipt({
          ...receipt,
          'applied': true,
          'resultHeadOid': _commit,
          'plan': {...(receipt['plan'] as Map), 'treeOid': '8' * 40},
        }),
        throwsFormatException,
      );
      expect(
        ready.verifyReceipt({
          ...receipt,
          'applied': true,
          'resultHeadOid': _commit,
        }),
        _commit,
      );
    },
  );

  testWidgets(
    'nested merge previews all conflict sides and confirms resolved tree',
    (tester) async {
      final client = _IntegrationClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-integrate-target-topic/feature')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-integrate-review')));
      await tester.pumpAndSettle();
      expect(find.text('Conflicts require review'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('nested-integrate-apply')),
        findsNothing,
      );
      expect(client.applies, isEmpty);
      await tester.tap(
        find.byKey(const ValueKey('nested-integrate-preview-note.txt')),
      );
      await tester.pumpAndSettle();
      expect(find.text('current\n'), findsOneWidget);
      await tester.tap(find.text('Theirs'));
      await tester.pumpAndSettle();
      expect(find.text('incoming\n'), findsOneWidget);
      await tester.tap(find.text('Base'));
      await tester.pumpAndSettle();
      expect(find.text('old\n'), findsOneWidget);
      await tester.tap(find.text('Close'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-integrate-theirs-note.txt')),
      );
      await tester.pumpAndSettle();
      final reviewResolutions = find.byKey(
        const ValueKey('nested-integrate-review-resolutions'),
      );
      await tester.ensureVisible(reviewResolutions);
      await tester.pumpAndSettle();
      await tester.tap(reviewResolutions);
      await tester.pumpAndSettle();
      expect(client.reviews.last.choices, {
        'note.txt': MobileNestedConflictChoice.theirs,
      });
      final apply = find.byKey(const ValueKey('nested-integrate-apply'));
      await tester.ensureVisible(apply);
      await tester.pumpAndSettle();
      await tester.tap(apply);
      await tester.pumpAndSettle();
      expect(find.text('Confirm Merge?'), findsOneWidget);
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-integrate-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.single.selection.target.oid, _commit);
      expect(client.head, '9' * 40);
      expect(find.text('Integration completed.'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('nested cherry-pick merge commit requires explicit mainline', (
    tester,
  ) async {
    final client = _IntegrationClient()..conflict = false;
    await _mount(tester, client, () => true);
    await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('nested-integrate-action')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Cherry-pick').last);
    await tester.pumpAndSettle();
    final target = find.byKey(
      const ValueKey('nested-integrate-target-topic/merge'),
    );
    await tester.ensureVisible(target);
    await tester.pumpAndSettle();
    await tester.tap(target);
    await tester.pumpAndSettle();
    final review = find.byKey(const ValueKey('nested-integrate-review'));
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await tester.tap(find.byKey(const ValueKey('nested-integrate-mainline')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Parent 2').last);
    await tester.pumpAndSettle();
    await tester.ensureVisible(review);
    await tester.tap(review);
    await tester.pumpAndSettle();
    expect(client.reviews.single.mainline, 2);
    expect(
      client.reviews.single.action,
      MobileNestedIntegrationAction.cherryPick,
    );
    expect(client.applies, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'nested integration blocks dirty or retired Hosts and unknown results',
    (tester) async {
      final client = _IntegrationClient()..enabled = false;
      var current = true;
      await _mount(tester, client, () => current);
      expect(
        find.byKey(const ValueKey('nested-git-integration')),
        findsNothing,
      );
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      client.enabled = true;
      client.dirty = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-integration')));
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<FilledButton>(
              find.byKey(const ValueKey('nested-integrate-review')),
            )
            .onPressed,
        isNull,
      );
      client.dirty = false;
      client.conflict = false;
      await tester.tap(find.byKey(const ValueKey('nested-integrate-refresh')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-integrate-target-topic/feature')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-integrate-review')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-integrate-apply')));
      await tester.pumpAndSettle();
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(find.byKey(const ValueKey('nested-integrate-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  test('nested tag selection pins object and commit, rejects conflicting names and wrong receipts', () async {
    final client = _TagClient();
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    final anchor = await client.loadNestedGitHistory(scope);
    final raw = client.tagJson(anchor);
    final catalog = MobileNestedGitTagCatalog.parse(raw, anchor);
    expect(
      () =>
          MobileNestedGitTagCatalog.parse({...raw, 'gitRoot': 'outer'}, anchor),
      throwsFormatException,
    );
    expect(
      MobileNestedGitTagSelection.create(
        catalog,
        'Release/V1',
        anchor.items.first,
      ),
      isNull,
    );
    expect(
      MobileNestedGitTagSelection.create(
        catalog,
        'release/v1/sub',
        anchor.items.first,
      ),
      isNull,
    );
    expect(
      MobileNestedGitTagSelection.create(catalog, 'CON', anchor.items.first),
      isNull,
    );
    final tag = catalog.items.last;
    final compare = MobileNestedGitRevisionSelection.tag(catalog, tag);
    expect(compare.request['targetTagOid'], tag.oid);
    expect(compare.request['targetCommit'], tag.commitOid);
    expect(
      compare.matches({
        ...compare.request,
        'targetTagOid': '9' * 40,
        'baseCommit': compare.baseCommit,
      }),
      isFalse,
    );
    final selection = MobileNestedGitTagSelection.create(
      catalog,
      'release/v3',
      anchor.items[3],
      message: 'Annotation',
    )!;
    final review = await client.reviewNestedGitTag(selection);
    expect(
      () => review.verifyReceipt({
        ...selection.request,
        'reviewToken': _token,
        'applied': true,
        'createdTag': {
          'name': 'release/v3',
          'oid': 'f' * 40,
          'commitOid': _head,
          'annotated': true,
          'summary': 'Annotation',
        },
      }),
      throwsFormatException,
    );
  });

  testWidgets(
    'nested tag search opens exact tag comparison and reviewed deletion',
    (tester) async {
      final client = _TagClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-tags')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('nested-tag-search')),
        'second release',
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('nested-tag-release/v1')), findsNothing);
      await tester.tap(find.byKey(const ValueKey('nested-tag-release/v2')));
      await tester.pumpAndSettle();
      expect(client.revisions.single.kind, 'tag');
      expect(client.revisions.single.targetTagOid, 'e' * 40);
      expect(client.revisions.single.targetCommit, _HistoryClient.oidFor(2));
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-tag-delete-release/v2')),
      );
      await tester.pumpAndSettle();
      expect(find.text('Delete local tag?'), findsOneWidget);
      expect(find.text('e' * 40), findsOneWidget);
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-tag-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.single.selection.tagOid, 'e' * 40);
      expect(client.tags.single['name'], 'release/v1');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested annotated tag creation selects exact recent commit and confirms',
    (tester) async {
      final client = _TagClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-tags')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-tag-create')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('nested-tag-name')),
        'release/v3',
      );
      await tester.tap(find.byKey(const ValueKey('nested-tag-commit')));
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining('Commit 1').first);
      await tester.pumpAndSettle();
      final annotate = find.byKey(const ValueKey('nested-tag-annotated'));
      await tester.ensureVisible(annotate);
      await tester.tap(annotate);
      await tester.pumpAndSettle();
      final message = find.byKey(const ValueKey('nested-tag-message'));
      await tester.ensureVisible(message);
      await tester.enterText(message, 'Release notes');
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-tag-create-review')));
      await tester.pumpAndSettle();
      expect(client.applies, isEmpty);
      expect(find.text('Create local tag?'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('nested-tag-confirm')));
      await tester.pumpAndSettle();
      final selection = client.applies.single.selection;
      expect(selection.name, 'release/v3');
      expect(selection.message, 'Release notes');
      expect(selection.commitOid, _HistoryClient.oidFor(1));
      expect(client.tags.last['annotated'], true);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested tag mutations are hidden on old Host and blocked after Host retirement',
    (tester) async {
      final client = _TagClient()..enabled = false;
      var current = true;
      await _mount(tester, client, () => current);
      expect(find.byKey(const ValueKey('nested-git-tags')), findsNothing);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      client.enabled = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-tags')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-tag-delete-release/v2')),
      );
      await tester.pumpAndSettle();
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(find.byKey(const ValueKey('nested-tag-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'nested batch selections use catalog order and exact OID receipts',
    () async {
      final client = _StashClient()..batchIgnore = true;
      client.rows.insert(1, {
        'oid': 'd' * 40,
        'message': 'Second tracked stash',
        'trackedOnly': true,
      });
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final catalog = await client.loadNestedGitStashes(scope);
      final first = catalog.items[0], second = catalog.items[1];
      final selection = MobileNestedGitStashSelection.select(
        catalog,
        MobileNestedGitStashAction.dropBatch,
        batch: [second, first],
      )!;
      expect(selection.request['stashOids'], [first.oid, second.oid]);
      expect(
        MobileNestedGitStashSelection.select(
          catalog,
          MobileNestedGitStashAction.dropBatch,
          batch: [first, first],
        ),
        isNull,
      );
      expect(
        MobileNestedGitStashSelection.select(
          catalog,
          MobileNestedGitStashAction.dropBatch,
          batch: [catalog.items.last],
        ),
        isNull,
      );
      final review = await client.reviewNestedGitStash(selection);
      expect(
        () => review.verifyReceipt({
          ...selection.request,
          'reviewToken': review.token,
          'reviewPaths': review.paths,
          'applied': true,
          'savedOid': null,
          'removedOids': [first.oid],
        }),
        throwsFormatException,
      );
      final ignore = MobileNestedGitStashSelection.select(
        catalog,
        MobileNestedGitStashAction.ignore,
        path: 'new.txt',
      )!;
      expect(
        () => MobileNestedGitStashReview.parse({
          ...ignore.request,
          'reviewToken': _token,
          'reviewPaths': ['new.txt'],
          'applied': false,
          'savedOid': null,
          'ignorePattern': '/*.txt',
        }, ignore),
        throwsFormatException,
      );
      expect(
        nestedLiteralIgnorePattern('logs/[temp] #!.txt'),
        r'/logs/\[temp\]\ \#\!.txt',
      );
    },
  );

  testWidgets(
    'nested batch drop keeps selections hidden by search and previews exact IDs',
    (tester) async {
      final client = _StashClient()..batchIgnore = true;
      client.rows.insert(1, {
        'oid': 'd' * 40,
        'message': 'Second tracked stash',
        'trackedOnly': true,
      });
      client.rows.insert(2, {
        'oid': 'c' * 40,
        'message': 'Third retained stash',
        'trackedOnly': true,
      });
      final language = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(language.dispose);
      await _mount(tester, client, () => true, language: language);
      await tester.tap(find.byKey(const ValueKey('nested-git-stashes')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-stash-select-mode')));
      await tester.pumpAndSettle();
      final first = 'e' * 40, second = 'd' * 40;
      final firstCheckbox = find.byKey(ValueKey('nested-stash-select-$first'));
      await tester.ensureVisible(firstCheckbox);
      await tester.tap(firstCheckbox);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('nested-stash-search')),
        'second',
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-stash-select-visible')),
      );
      await tester.pumpAndSettle();
      language.value = const Locale('zh', 'TW');
      await tester.pumpAndSettle();
      expect(find.text('已選 2 / 50'), findsOneWidget);
      expect(find.text('second'), findsOneWidget);
      expect(client.applies, isEmpty);
      language.value = const Locale('en');
      await tester.pumpAndSettle();
      expect(find.text('2 / 50 selected'), findsOneWidget);
      await tester.tap(
        find.byKey(const ValueKey('nested-stash-drop-selected')),
      );
      await tester.pumpAndSettle();
      expect(find.text('2 selected stashes'), findsOneWidget);
      expect(find.text(first), findsOneWidget);
      expect(find.text(second), findsOneWidget);
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-stash-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.single.selection.batch.map((item) => item.oid), [
        first,
        second,
      ]);
      expect(client.rows.map((row) => row['oid']), ['c' * 40, 'f' * 40]);
      expect(client.staged, isTrue);
      expect(client.unstaged, isTrue);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested selection is retired on changed catalog and old Host hides controls',
    (tester) async {
      final client = _StashClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-stashes')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('nested-stash-select-mode')),
        findsNothing,
      );
      client.batchIgnore = true;
      await tester.tap(find.byKey(const ValueKey('nested-stash-refresh')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-stash-select-mode')));
      await tester.pumpAndSettle();
      final checkbox = find.byKey(ValueKey('nested-stash-select-${'e' * 40}'));
      await tester.ensureVisible(checkbox);
      await tester.tap(checkbox);
      await tester.pumpAndSettle();
      client.stashToken = '9' * 64;
      await tester.tap(find.byKey(const ValueKey('nested-stash-refresh')));
      await tester.pumpAndSettle();
      expect(find.textContaining('Selection cleared'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('nested-stash-drop-selected')),
        findsNothing,
      );
      expect(client.applies, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested literal ignore confirms exact pattern and reports actual result',
    (tester) async {
      final client = _StashClient()..batchIgnore = true;
      await _mount(tester, client, () => true);
      final action = find.byKey(const ValueKey('nested-ignore-new.txt'));
      final scrollable = tester.state<ScrollableState>(
        find.byType(Scrollable).first,
      );
      scrollable.position.jumpTo(scrollable.position.maxScrollExtent);
      await tester.pumpAndSettle();
      await tester.ensureVisible(action);
      await tester.pumpAndSettle();
      expect(tester.widget<IconButton>(action).onPressed, isNotNull);
      await tester.tap(action);
      await tester.pumpAndSettle();
      expect(find.text('Ignore untracked file?'), findsOneWidget);
      expect(find.textContaining('/new.txt'), findsOneWidget);
      expect(client.applies, isEmpty);
      client.ignoreEffective = false;
      await tester.tap(find.byKey(const ValueKey('nested-ignore-confirm')));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('another ignore rule overrides it'),
        findsOneWidget,
      );
      expect(client.ignored, isFalse);
      final refreshed = tester.state<ScrollableState>(
        find.byType(Scrollable).first,
      );
      refreshed.position.jumpTo(refreshed.position.maxScrollExtent);
      await tester.pumpAndSettle();
      await tester.ensureVisible(action);
      await tester.pumpAndSettle();
      await tester.tap(action);
      await tester.pumpAndSettle();
      client.ignoreEffective = true;
      await tester.tap(find.byKey(const ValueKey('nested-ignore-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.last.selection.path, 'new.txt');
      expect(client.ignored, isTrue);
      expect(client.staged, isTrue);
      expect(action, findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  test('nested stash receipts bind scope, reviewed paths and OID', () async {
    final client = _StashClient();
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    final raw = client.catalogJson(scope);
    final catalog = MobileNestedGitStashCatalog.parse(raw, scope);
    expect(
      () => MobileNestedGitStashCatalog.parse({
        ...raw,
        'gitRoot': 'outer',
      }, scope),
      throwsFormatException,
    );
    expect(
      MobileNestedGitStashSelection.select(
        catalog,
        MobileNestedGitStashAction.apply,
        item: catalog.items.first,
      ),
      isNull,
    );
    expect(
      MobileNestedGitStashSelection.select(
        catalog,
        MobileNestedGitStashAction.drop,
        item: catalog.items.last,
      ),
      isNull,
    );
    expect(
      MobileNestedGitStashSelection.select(
        catalog,
        MobileNestedGitStashAction.discard,
        path: 'new.txt',
      ),
      isNull,
    );
    final selection = MobileNestedGitStashSelection.select(
      catalog,
      MobileNestedGitStashAction.discard,
      path: 'note.txt',
    )!;
    final review = await client.reviewNestedGitStash(selection);
    expect(review.applyRequest['confirmed'], true);
    expect(
      () => review.verifyReceipt({
        ...selection.request,
        'reviewToken': _token,
        'applied': true,
        'reviewPaths': ['new.txt'],
        'savedOid': null,
      }),
      throwsFormatException,
    );
    expect(
      () => catalog.parsePreview({
        ...catalog.previewRequest(catalog.items.first),
        'oid': 'f' * 40,
      }, catalog.items.first),
      throwsFormatException,
    );
  });

  testWidgets(
    'nested stash save requires review, searchable exact preview and drop',
    (tester) async {
      final client = _StashClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-stashes')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-stash-save')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('nested-stash-description')),
        'Saved work',
      );
      await tester.tap(
        find.byKey(const ValueKey('nested-stash-description-next')),
      );
      await tester.pumpAndSettle();
      expect(client.applies, isEmpty);
      expect(find.text('Review Save stash'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('nested-stash-confirm')));
      await tester.pumpAndSettle();
      expect(
        client.applies.single.selection.action,
        MobileNestedGitStashAction.save,
      );
      expect(client.staged, isFalse);
      expect(client.unstaged, isFalse);
      await tester.enterText(
        find.byKey(const ValueKey('nested-stash-search')),
        'saved work',
      );
      await tester.pumpAndSettle();
      final saved = '1' * 40;
      await tester.tap(find.byKey(ValueKey('nested-stash-$saved')));
      await tester.pumpAndSettle();
      expect(client.previews, [saved]);
      expect(find.text('Staged'), findsOneWidget);
      await tester.tap(find.text('Unstaged'));
      await tester.pumpAndSettle();
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('nested-stash-actions-$saved')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('nested-stash-drop-$saved')));
      await tester.pumpAndSettle();
      expect(client.applies, hasLength(1));
      await tester.tap(find.byKey(const ValueKey('nested-stash-confirm')));
      await tester.pumpAndSettle();
      expect(client.rows.any((row) => row['oid'] == saved), isFalse);
      expect(client.rows, hasLength(2));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested stash apply and pop exact OID; unconfirmed result blocks actions',
    (tester) async {
      final client = _StashClient()
        ..staged = false
        ..unstaged = false;
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-stashes')));
      await tester.pumpAndSettle();
      final oid = 'e' * 40;
      await tester.tap(find.byKey(ValueKey('nested-stash-actions-$oid')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('nested-stash-apply-$oid')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-stash-confirm')));
      await tester.pumpAndSettle();
      expect(client.rows, hasLength(2));
      expect(client.applies.single.selection.item!.oid, oid);
      client.staged = client.unstaged = false;
      await tester.tap(find.byKey(const ValueKey('nested-stash-refresh')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('nested-stash-actions-$oid')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('nested-stash-pop-$oid')));
      await tester.pumpAndSettle();
      client.failApply = true;
      await tester.tap(find.byKey(const ValueKey('nested-stash-confirm')));
      await tester.pumpAndSettle();
      expect(client.rows, hasLength(2));
      expect(find.textContaining('Stash result unconfirmed'), findsOneWidget);
      expect(find.byKey(ValueKey('nested-stash-actions-$oid')), findsNothing);
      client.failApply = false;
      await tester.tap(find.byKey(const ValueKey('nested-stash-refresh')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('nested-stash-actions-$oid')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('nested-stash-pop-$oid')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-stash-confirm')));
      await tester.pumpAndSettle();
      expect(client.rows, hasLength(1));
      expect(client.rows.single['trackedOnly'], false);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('nested discard keeps staged edits and refuses retired Host', (
    tester,
  ) async {
    final client = _StashClient();
    var current = true;
    await _mount(tester, client, () => current);
    final discard = find.byKey(const ValueKey('nested-discard-note.txt'));
    await tester.ensureVisible(discard);
    await tester.tap(discard);
    await tester.pumpAndSettle();
    expect(find.text('Discard unstaged changes?'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('nested-discard-confirm')));
    await tester.pumpAndSettle();
    expect(client.staged, isTrue);
    expect(client.unstaged, isFalse);
    expect(client.applies.single.selection.path, 'note.txt');
    expect(find.byKey(const ValueKey('nested-discard-new.txt')), findsNothing);
    client.unstaged = true;
    // Open a fresh scope and retire the Host while its confirmation is open.
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    await _mount(tester, client, () => current);
    await tester.ensureVisible(discard);
    await tester.tap(discard);
    await tester.pumpAndSettle();
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.byKey(const ValueKey('nested-discard-confirm')));
    await tester.pumpAndSettle();
    expect(client.applies, hasLength(1));
    expect(tester.takeException(), isNull);
  });

  test(
    'sync selections require exact upstream, divergence and clean pull',
    () async {
      final client = _SyncClient();
      Future<MobileNestedGitRemoteCatalog> catalog() async {
        final scope = await client.loadNestedGitScope('ws', 'packages/inner');
        return client.loadNestedGitRemoteStatus(
          await client.loadNestedGitHistory(scope),
        );
      }

      var current = await catalog();
      final target = current.items.first;
      final pull = MobileNestedGitSyncSelection.select(
        current,
        MobileNestedGitSyncAction.pull,
        'origin',
        target: target,
      )!;
      final review = await client.reviewNestedGitSync(pull);
      expect(pull.resultHead, _commit);
      expect(review.applyRequest['confirmed'], true);
      expect(review.applyRequest['expectedTargetOid'], _commit);
      expect(
        () => review.verifyReceipt({
          ...pull.request,
          'reviewToken': _token,
          'applied': true,
          'resultHeadOid': _head,
        }),
        throwsFormatException,
      );
      expect(
        () => review.verifyReceipt({
          ...pull.request,
          'gitRoot': 'outer',
          'reviewToken': _token,
          'applied': true,
          'resultHeadOid': _commit,
        }),
        throwsFormatException,
      );
      expect(
        MobileNestedGitSyncSelection.select(
          current,
          MobileNestedGitSyncAction.push,
          'origin',
          target: target,
        ),
        isNull,
      );
      expect(
        MobileNestedGitSyncSelection.select(
          current,
          MobileNestedGitSyncAction.pull,
          'upstream',
          target: current.items.last,
        ),
        isNull,
      );
      client.dirty = true;
      current = await catalog();
      expect(
        MobileNestedGitSyncSelection.select(
          current,
          MobileNestedGitSyncAction.pull,
          'origin',
          target: current.items.first,
        ),
        isNull,
      );
      client.ahead = 1;
      current = await catalog();
      expect(
        MobileNestedGitSyncSelection.select(
          current,
          MobileNestedGitSyncAction.push,
          'origin',
          target: current.items.first,
        ),
        isNull,
      );
      client.behind = 0;
      current = await catalog();
      expect(
        MobileNestedGitSyncSelection.select(
          current,
          MobileNestedGitSyncAction.push,
          'origin',
          target: current.items.first,
        ),
        isNotNull,
      );
      expect(
        MobileNestedGitSyncSelection.select(
          current,
          MobileNestedGitSyncAction.setUpstream,
          'upstream',
          target: current.items.last,
        ),
        isNotNull,
      );
      expect(
        MobileNestedGitSyncSelection.select(
          current,
          MobileNestedGitSyncAction.fetch,
          'missing',
        ),
        isNull,
      );
    },
  );

  Future<void> syncMenu(WidgetTester tester, String action) async {
    await tester.tap(find.byKey(const ValueKey('nested-remote-sync-menu')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(ValueKey('nested-sync-$action')));
    await tester.pumpAndSettle();
  }

  testWidgets(
    'nested sync fetch confirms target and does not retry uncertain result',
    (tester) async {
      final client = _SyncClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
      await tester.pumpAndSettle();
      await syncMenu(tester, 'fetch');
      await tester.tap(find.byKey(const ValueKey('nested-sync-target-origin')));
      await tester.pumpAndSettle();
      expect(find.text('Review Fetch'), findsOneWidget);
      expect(client.applies, isEmpty);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(client.applies, isEmpty);
      await syncMenu(tester, 'fetch');
      await tester.tap(find.byKey(const ValueKey('nested-sync-target-origin')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.single.selection.remote, 'origin');
      expect(client.applies.single.selection.target, isNull);
      expect(find.text('Fetch completed.'), findsOneWidget);
      expect(client.statuses.length, greaterThanOrEqualTo(2));
      client.failApply = true;
      await syncMenu(tester, 'fetch');
      await tester.tap(find.byKey(const ValueKey('nested-sync-target-origin')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies, hasLength(2));
      expect(
        find.textContaining('Synchronization result not confirmed'),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('nested-remote-sync-menu')),
        findsNothing,
      );
      await tester.tap(find.byKey(const ValueKey('nested-remote-refresh')));
      await tester.pumpAndSettle();
      expect(client.applies, hasLength(2));
      expect(
        find.byKey(const ValueKey('nested-remote-sync-menu')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested sync pull push and upstream require reviewed exact commits',
    (tester) async {
      final client = _SyncClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
      await tester.pumpAndSettle();
      await syncMenu(tester, 'pull');
      expect(find.text('Review Pull (fast-forward)'), findsOneWidget);
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.single.selection.target!.oid, _commit);
      expect(client.head, _commit);
      expect(find.text('Ahead 0 · Behind 0'), findsOneWidget);
      client.head = _head;
      client.ahead = 1;
      await tester.tap(find.byKey(const ValueKey('nested-remote-refresh')));
      await tester.pumpAndSettle();
      await syncMenu(tester, 'push');
      await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
      await tester.pumpAndSettle();
      expect(
        client.applies.last.selection.action,
        MobileNestedGitSyncAction.push,
      );
      expect(client.applies.last.selection.head, _head);
      await syncMenu(tester, 'setUpstream');
      await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
      await tester.pumpAndSettle();
      expect(client.applies.last.selection.target!.name, 'upstream/topic');
      expect(find.text('Upstream: upstream/topic'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('remote branch capability gates new actions on older Hosts', (
    tester,
  ) async {
    final client = _SyncClient();
    await _mount(tester, client, () => true);
    await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('nested-remote-sync-menu')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('nested-sync-fetch')), findsOneWidget);
    for (final action in ['checkoutRemote', 'publish', 'deleteRemote']) {
      expect(find.byKey(ValueKey('nested-sync-$action')), findsNothing);
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('nested remote checkout uses reviewed branch and commit', (
    tester,
  ) async {
    final client = _SyncClient()..remoteBranchActions = true;
    await _mount(tester, client, () => true);
    await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
    await tester.pumpAndSettle();
    await syncMenu(tester, 'checkoutRemote');
    expect(find.text('New local branch: topic'), findsOneWidget);
    expect(client.applies, isEmpty);
    await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
    await tester.pumpAndSettle();
    expect(client.applies.single.selection.resultBranch, 'topic');
    expect(client.applies.single.selection.target!.oid, _head);
    expect(client.branch, 'topic');
    expect(client.upstream, 'upstream/topic');
    expect(tester.takeException(), isNull);
  });

  testWidgets('nested publish creates only current branch and sets upstream', (
    tester,
  ) async {
    final client = _SyncClient()
      ..remoteBranchActions = true
      ..branch = 'feature/publish'
      ..upstream = null;
    await _mount(tester, client, () => true);
    await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
    await tester.pumpAndSettle();
    await syncMenu(tester, 'publish');
    await tester.tap(
      find.byKey(const ValueKey('nested-sync-target-origin/feature/publish')),
    );
    await tester.pumpAndSettle();
    expect(client.applies, isEmpty);
    await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
    await tester.pumpAndSettle();
    expect(
      client.applies.single.selection.request['expectedTargetOid'],
      isNull,
    );
    expect(
      client.applies.single.selection.request['remoteBranch'],
      'feature/publish',
    );
    expect(client.upstream, 'origin/feature/publish');
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'nested remote deletion confirms exact target and preserves HEAD',
    (tester) async {
      final client = _SyncClient()..remoteBranchActions = true;
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
      await tester.pumpAndSettle();
      await syncMenu(tester, 'deleteRemote');
      expect(client.reviews.single.target!.name, 'upstream/topic');
      expect(client.applies, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
      await tester.pumpAndSettle();
      expect(client.removedTargets, {'upstream/topic'});
      expect(client.branch, 'main');
      expect(client.head, _head);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('retired Host during sync confirmation never applies', (
    tester,
  ) async {
    final client = _SyncClient();
    var current = true;
    await _mount(tester, client, () => current);
    await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
    await tester.pumpAndSettle();
    await syncMenu(tester, 'pull');
    expect(client.reviews, hasLength(1));
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.byKey(const ValueKey('nested-sync-confirm')));
    await tester.pumpAndSettle();
    expect(client.applies, isEmpty);
    expect(
      find.text('Repository scope changed. Return to Source Control.'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('retired Host never displays late remote catalog', (
    tester,
  ) async {
    final client = _RemoteClient()
      ..pendingRemote = Completer<MobileNestedGitRemoteCatalog>();
    var current = true;
    await _mount(tester, client, () => current);
    await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(client.anchors, hasLength(1));
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    final anchor = client.anchors.single;
    client.pendingRemote!.complete(
      MobileNestedGitRemoteCatalog.parse(client.remoteJson(anchor), anchor),
    );
    await tester.pumpAndSettle();
    expect(
      find.text('Repository scope changed. Return to Source Control.'),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('nested-remote-origin/main')),
      findsNothing,
    );
    expect(client.revisions, isEmpty);
    expect(tester.takeException(), isNull);
  });

  test(
    'nested remote catalog rejects wrong scope and upstream identity',
    () async {
      final client = _RemoteClient();
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final anchor = await client.loadNestedGitHistory(scope);
      final raw = client.remoteJson(anchor);
      final catalog = MobileNestedGitRemoteCatalog.parse(raw, anchor);
      expect(catalog.ahead, 2);
      expect(catalog.behind, 1);
      final selection = MobileNestedGitRevisionSelection.remote(
        catalog,
        catalog.items.first,
      );
      expect(selection.kind, 'remote');
      expect(selection.baseCommit, _head);
      expect(selection.targetCommit, _commit);
      expect(selection.targetBranch, 'origin/main');
      for (final invalid in [
        {...raw, 'gitRoot': 'outer'},
        {...raw, 'scopeToken': 'c' * 64},
        {...raw, 'upstreamOid': _head},
        {...raw, 'ahead': -1},
        {...raw, 'upstreamState': 'missing'},
        {
          ...raw,
          'items': [
            {
              'name': 'origin/main',
              'remote': 'upstream',
              'branch': 'main',
              'oid': _commit,
            },
          ],
        },
        {
          ...raw,
          'items': [
            {
              'name': 'origin/HEAD',
              'remote': 'origin',
              'branch': 'HEAD',
              'oid': _commit,
            },
          ],
        },
      ]) {
        expect(
          () => MobileNestedGitRemoteCatalog.parse(invalid, anchor),
          throwsFormatException,
        );
      }
    },
  );

  testWidgets(
    'remote branch status searches and compares pinned tracking ref',
    (tester) async {
      final client = _RemoteClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-remotes')));
      await tester.pumpAndSettle();
      expect(find.text('Upstream: origin/main'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('nested-remote-divergence')),
        findsOneWidget,
      );
      await tester.enterText(
        find.byKey(const ValueKey('nested-remote-search')),
        'origin',
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('nested-remote-upstream/topic')),
        findsNothing,
      );
      await tester.tap(find.byKey(const ValueKey('nested-remote-origin/main')));
      await tester.pumpAndSettle();
      expect(find.text('Remote branch comparison'), findsOneWidget);
      expect(client.revisions.single.kind, 'remote');
      expect(client.revisions.single.targetBranch, 'origin/main');
      await tester.tap(find.byKey(const ValueKey('nested-revision-note.txt')));
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(client.revisionPaths, ['note.txt']);
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'file inspection binds path and rejects invalid offset or attribution',
    () async {
      final client = _FileHistoryClient();
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final anchor = await client.loadNestedGitHistory(scope);
      expect(
        () => nestedFileInspectionRequest(anchor, '../outer', 0, blame: false),
        throwsArgumentError,
      );
      expect(
        () => nestedFileInspectionRequest(anchor, 'note.txt', 1, blame: true),
        throwsArgumentError,
      );
      final page = await client.loadNestedGitFileHistory(
        anchor,
        'note.txt',
        offset: 40,
      );
      expect(page.items.single.status, 'added');
      expect(
        MobileNestedGitRevisionSelection.fileCommit(
          page,
          page.items.single,
        ).baseCommit,
        isNull,
      );
      final raw = <String, Object?>{
        ...nestedFileInspectionRequest(anchor, 'note.txt', 60, blame: true),
        'version': 'head',
        'totalLines': 61,
        'nextOffset': null,
        'lines': [
          {
            'line': 61,
            'text': 'committed',
            'textTruncated': false,
            'commitId': _head,
            'author': 'A',
            'summary': 'C',
          },
        ],
      };
      expect(
        MobileNestedGitBlamePage.parse(
          raw,
          anchor,
          'note.txt',
          60,
        ).lines.single.line,
        61,
      );
      expect(
        () => MobileNestedGitBlamePage.parse(
          {...raw, 'gitRoot': 'outer'},
          anchor,
          'note.txt',
          60,
        ),
        throwsFormatException,
      );
      expect(
        () => MobileNestedGitBlamePage.parse(
          {...raw, 'relativePath': 'other'},
          anchor,
          'note.txt',
          60,
        ),
        throwsFormatException,
      );
      expect(
        () => MobileNestedGitBlamePage.parse(
          {...raw, 'version': 'saved'},
          anchor,
          'note.txt',
          60,
        ),
        throwsFormatException,
      );
      expect(
        () => MobileNestedGitBlamePage.parse(
          {
            ...raw,
            'lines': [
              {'line': 62},
            ],
          },
          anchor,
          'note.txt',
          60,
        ),
        throwsFormatException,
      );
    },
  );

  testWidgets(
    'nested file history scans empty pages, opens exact patch and pages HEAD blame',
    (tester) async {
      final client = _FileHistoryClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-history')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-file-history-open')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('nested-file-history-path')),
        'note.txt',
      );
      await tester.tap(find.text('Open file'));
      await tester.pumpAndSettle();
      expect(client.fileOffsets, [0]);
      expect(
        find.text('No changes in this page. Load more commits.'),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('nested-file-load-more')));
      await tester.pumpAndSettle();
      expect(client.fileOffsets, [0, 40]);
      await tester.tap(
        find.byKey(ValueKey('nested-file-commit-${_HistoryClient.oidFor(40)}')),
      );
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(client.revisionPaths, ['note.txt']);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-file-blame-mode')));
      await tester.pumpAndSettle();
      expect(client.blameOffsets, [0]);
      expect(find.text('Committed text only · 60/61 lines'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('nested-file-load-more')));
      await tester.pumpAndSettle();
      expect(client.blameOffsets, [0, 60]);
      expect(find.text('Committed text only · 61/61 lines'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  test('nested revision models reject stale scope, wrong branch and unrelated paths', () async {
    final client = _HistoryClient();
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    final page = await client.loadNestedGitHistory(scope);
    expect(page.nextOffset, 40);
    final commit = page.items.first;
    final selection = MobileNestedGitRevisionSelection.commit(page, commit);
    final raw = <String, Object?>{
      ...selection.request,
      'baseCommit': selection.baseCommit,
      'revisionToken': 'f' * 64,
      'truncated': false,
      'omitted': 0,
      'items': [
        {'relativePath': 'note.txt', 'status': 'modified'},
      ],
    };
    for (final bad in [
      {...raw, 'gitRoot': 'outer'},
      {...raw, 'scopeToken': 'a' * 64 + '0'},
      {...raw, 'baseCommit': _commit},
      {...raw, 'targetCommit': _commit},
      {...raw, 'targetBranch': 'other'},
      {
        ...raw,
        'items': [
          {'relativePath': '../outer', 'status': 'modified'},
        ],
      },
    ]) {
      expect(
        () => MobileNestedGitRevisionFiles.parse(bad, selection),
        throwsFormatException,
      );
    }
    final files = MobileNestedGitRevisionFiles.parse(raw, selection);
    expect(() => files.patchRequest('other.txt'), throwsArgumentError);
    final patch = <String, Object?>{
      ...files.patchRequest('note.txt'),
      'baseCommit': selection.baseCommit,
      'patch': '+inner',
      'truncated': false,
      'fullContext': false,
    };
    expect(files.parsePatch(patch, 'note.txt').patch, '+inner');
    expect(
      () => files.parsePatch({...patch, 'revisionToken': 'c' * 64}, 'note.txt'),
      throwsFormatException,
    );
    expect(
      () => MobileNestedGitHistoryPage.request(scope, 40, null),
      throwsArgumentError,
    );
  });

  testWidgets(
    'nested history pages and search open exact commit diff and branch comparison',
    (tester) async {
      final client = _HistoryClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-history')));
      await tester.pumpAndSettle();
      expect(client.historyOffsets, [0]);
      expect(find.text('40 commits loaded'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('nested-history-more')));
      await tester.pumpAndSettle();
      expect(client.historyOffsets, [0, 40]);
      expect(find.text('41 commits loaded'), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('nested-history-search')),
        'Old initial',
      );
      await tester.pumpAndSettle();
      final root = find.byKey(
        ValueKey('nested-history-${_HistoryClient.oidFor(40)}'),
      );
      expect(root, findsOneWidget);
      await tester.tap(root);
      await tester.pumpAndSettle();
      expect(client.revisions.single.baseCommit, isNull);
      expect(find.text('Base: Empty tree'), findsOneWidget);
      final path = find.byKey(const ValueKey('nested-revision-note.txt'));
      await tester.tap(path);
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(client.revisionPaths, ['note.txt']);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-history-compare')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-compare-branch-topic/feature')),
      );
      await tester.pumpAndSettle();
      expect(find.text('HEAD → selected branch'), findsOneWidget);
      expect(client.revisions.last.targetBranch, 'topic/feature');
      expect(client.revisions.last.baseCommit, _head);
      expect(client.revisions.last.targetCommit, _commit);
      expect(
        client.revisions.every((r) => r.page.scope.gitRoot == 'packages/inner'),
        isTrue,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested revision late patch is discarded after Host replacement',
    (tester) async {
      final client = _HistoryClient()
        ..pendingRevisionPatch = Completer<MobileNestedGitRevisionPatch>();
      var current = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-history')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('nested-history-$_head')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('nested-revision-note.txt')));
      await tester.pump();
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      client.pendingRevisionPatch!.complete(
        const MobileNestedGitRevisionPatch('+late', false),
      );
      await tester.pumpAndSettle();
      expect(find.byType(MobileGitPatchView), findsNothing);
      expect(
        find.text('Repository scope changed. Return to Source Control.'),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test('branch review and receipt reject foreign scope, stale OID and protected selection', () {
    final scope = MobileNestedGitScope.parse(
      scopeJson()..['localBranches'] = _branchJson(),
      'ws',
      'packages/inner',
    );
    final source = scope.localBranches!.items.singleWhere(
      (item) => !item.current,
    );
    final current = scope.localBranches!.items.singleWhere(
      (item) => item.current,
    );
    expect(
      validNestedBranchAction(
        scope,
        current,
        MobileNestedGitBranchAction.delete,
        null,
      ),
      isFalse,
    );
    expect(
      validNestedBranchAction(
        scope,
        source,
        MobileNestedGitBranchAction.checkout,
        null,
      ),
      isFalse,
    );
    expect(
      validNestedBranchAction(
        scope,
        source,
        MobileNestedGitBranchAction.create,
        'main',
      ),
      isFalse,
    );
    final request = MobileNestedGitBranchReview.buildRequest(
      scope,
      source,
      MobileNestedGitBranchAction.rename,
      'topic/renamed',
    );
    final raw = <String, Object?>{
      ...request,
      'reviewToken': _token,
      'applied': false,
      'resultBranch': 'main',
      'resultHeadOid': _head,
    };
    final review = MobileNestedGitBranchReview.parse(
      raw,
      scope,
      source,
      MobileNestedGitBranchAction.rename,
      'topic/renamed',
    );
    for (final bad in [
      {...raw, 'gitRoot': 'outer'},
      {...raw, 'sourceOid': _head},
      {...raw, 'newBranch': 'unexpected'},
      {...raw, 'resultBranch': 'other'},
    ]) {
      expect(
        () => MobileNestedGitBranchReview.parse(
          bad,
          scope,
          source,
          MobileNestedGitBranchAction.rename,
          'topic/renamed',
        ),
        throwsFormatException,
      );
    }
    review.verifyApplied({...raw, 'applied': true});
    expect(
      () => review.verifyApplied({
        ...raw,
        'applied': true,
        'reviewToken': 'e' * 64,
      }),
      throwsFormatException,
    );
  });

  testWidgets(
    'nested branch actions confirm and refresh exact local repository',
    (tester) async {
      final client = _BranchClient();
      await _mount(tester, client, () => true);
      await tester.tap(find.byKey(const ValueKey('nested-git-branches')));
      await tester.pumpAndSettle();
      Future<void> select(String branch, String action) async {
        final menu = find.byKey(ValueKey('nested-branch-actions-$branch'));
        await tester.ensureVisible(menu);
        await tester.tap(menu);
        await tester.pumpAndSettle();
        await tester.tap(find.text(action));
        await tester.pumpAndSettle();
      }

      Future<void> name(String value) async {
        await tester.enterText(
          find.byKey(const ValueKey('nested-branch-name')),
          value,
        );
        await tester.tap(find.text('Review'));
        await tester.pumpAndSettle();
      }

      Future<void> confirm() async {
        await tester.tap(find.byKey(const ValueKey('nested-branch-confirm')));
        await tester.pumpAndSettle();
      }

      await select('main', 'Create branch');
      await name('topic/new');
      expect(find.text('Create branch?'), findsOneWidget);
      expect(client.applied, isEmpty);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(client.applied, isEmpty);
      await select('main', 'Create branch');
      await name('topic/new');
      await confirm();
      expect(client.refs['topic/new'], _head);
      expect(
        find.byKey(const ValueKey('nested-branch-topic/new')),
        findsOneWidget,
      );
      await select('topic/new', 'Rename branch');
      await name('topic/renamed');
      await confirm();
      expect(client.refs.containsKey('topic/new'), isFalse);
      expect(client.refs['topic/renamed'], _head);
      await select('topic/renamed', 'Delete merged branch');
      await confirm();
      expect(client.refs.containsKey('topic/renamed'), isFalse);
      await select('topic/feature', 'Switch branch');
      await confirm();
      expect(client.active, 'topic/feature');
      expect(client.applied.map((review) => review.action).toList(), [
        MobileNestedGitBranchAction.create,
        MobileNestedGitBranchAction.rename,
        MobileNestedGitBranchAction.delete,
        MobileNestedGitBranchAction.checkout,
      ]);
      expect(
        client.applied.every(
          (review) => review.scope.gitRoot == 'packages/inner',
        ),
        isTrue,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Host replacement while branch confirmation is open prevents apply',
    (tester) async {
      final client = _BranchClient();
      var current = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-branches')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-branch-actions-topic/feature')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Switch branch'));
      await tester.pumpAndSettle();
      expect(find.text('Switch branch?'), findsOneWidget);
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(find.byKey(const ValueKey('nested-branch-confirm')));
      await tester.pumpAndSettle();
      expect(client.applied, isEmpty);
      expect(
        find.text('Repository scope changed. Return to Source Control.'),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test(
    'linked display catalog preserves checkout identity and write guards',
    () async {
      final legacy = await _LinkedReadClient().loadNestedGitScope(
        'ws',
        'packages/inner',
      );
      expect(legacy.displayBranches, isNull);
      for (final submodule in [false, true]) {
        final client = _LinkedReadClient(
          submodule: submodule,
          includeLinkedBranches: true,
        );
        final scope = await client.loadNestedGitScope('ws', 'packages/inner');
        expect(scope.localBranches!.items.length, submodule ? 0 : 1);
        final source = scope.displayBranches!.items.last;
        expect(source.name, 'topic/feature');
        expect(
          validNestedBranchAction(
            scope,
            source,
            MobileNestedGitBranchAction.checkout,
            null,
          ),
          isFalse,
        );
        final raw = client.linkedJson('packages/inner');
        (raw['linkedLocalBranches'] as Map)['headOid'] = _commit;
        expect(
          () => MobileNestedGitScope.parse(raw, 'ws', 'packages/inner'),
          throwsFormatException,
        );
      }
    },
  );

  for (final submodule in [false, true]) {
    testWidgets(
      'linked branch list is searchable without mutation controls (submodule=$submodule)',
      (tester) async {
        final client = _LinkedReadClient(
          submodule: submodule,
          includeLinkedBranches: true,
        );
        await _mount(tester, client, () => true);
        final entry = find.byKey(const ValueKey('nested-git-branches'));
        await tester.ensureVisible(entry);
        await tester.tap(entry);
        await tester.pumpAndSettle();
        expect(find.text('Local branches · Read-only'), findsOneWidget);
        expect(
          find.byKey(const ValueKey('nested-branch-topic/feature')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('nested-branch-linked/mobile')),
          submodule ? findsNothing : findsOneWidget,
        );
        expect(
          find.byType(PopupMenuButton<MobileNestedGitBranchAction>),
          findsNothing,
        );
        await tester.enterText(
          find.byKey(const ValueKey('nested-branch-search')),
          'feature',
        );
        await tester.pumpAndSettle();
        expect(
          find.byKey(const ValueKey('nested-branch-linked/mobile')),
          findsNothing,
        );
        expect(
          find.byKey(const ValueKey('nested-branch-topic/feature')),
          findsOneWidget,
        );
        expect(tester.takeException(), isNull);
      },
    );
  }

  test('linked branch create is exact and cannot switch or overwrite existing refs', () async {
    for (final detached in [false, true]) {
      final client = _LinkedBranchCreateClient(submodule: detached);
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final source = scope.displayBranches!.items.last;
      expect(scope.linkedBranchCreateSupported, isTrue);
      final request = MobileNestedGitBranchReview.buildRequest(
        scope,
        source,
        MobileNestedGitBranchAction.create,
        'mobile/new',
      );
      expect(request['inspectionToken'], scope.inspectionToken);
      expect(request['expectedBranch'], detached ? null : 'linked/mobile');
      expect(request['expectedHeadOid'], _head);
      expect(request['sourceOid'], _commit);
      for (final name in ['TOPIC/FEATURE', 'topic', 'topic/feature/nested']) {
        expect(
          validNestedBranchAction(
            scope,
            source,
            MobileNestedGitBranchAction.create,
            name,
          ),
          isFalse,
        );
      }
      for (final action in [
        MobileNestedGitBranchAction.checkout,
        MobileNestedGitBranchAction.delete,
        MobileNestedGitBranchAction.rename,
      ]) {
        expect(validNestedBranchAction(scope, source, action, null), isFalse);
      }
      final raw = client.linkedJson('packages/inner')
        ..remove('linkedLocalBranches');
      expect(
        () => MobileNestedGitScope.parse(raw, 'ws', 'packages/inner'),
        throwsFormatException,
      );
      final review = await client.reviewNestedGitBranch(
        scope,
        source,
        MobileNestedGitBranchAction.create,
        'mobile/new',
      );
      expect(
        () => review.verifyApplied({
          ...request,
          'inspectionToken': '0' * 64,
          'reviewToken': _token,
          'applied': true,
          'resultBranch': scope.branch,
          'resultHeadOid': _head,
        }),
        throwsFormatException,
      );
    }
  });

  for (final detached in [false, true]) {
    testWidgets(
      'linked local branch create confirms without checkout (detached=$detached)',
      (tester) async {
        final client = _LinkedBranchCreateClient(submodule: detached);
        await _mount(tester, client, () => true);
        final entry = find.byKey(const ValueKey('nested-git-branches'));
        await tester.ensureVisible(entry);
        await tester.tap(entry);
        await tester.pumpAndSettle();
        expect(find.text('Local branches · Create only'), findsOneWidget);
        await tester.tap(
          find.byKey(const ValueKey('nested-branch-actions-topic/feature')),
        );
        await tester.pumpAndSettle();
        expect(find.text('Switch branch'), findsNothing);
        expect(find.text('Rename branch'), findsNothing);
        expect(find.text('Delete merged branch'), findsNothing);
        await tester.tap(find.text('Create branch'));
        await tester.pumpAndSettle();
        await tester.enterText(
          find.byKey(const ValueKey('nested-branch-name')),
          'mobile/new',
        );
        await tester.tap(find.text('Review'));
        await tester.pumpAndSettle();
        expect(find.text('Create branch?'), findsOneWidget);
        expect(client.applied, isEmpty);
        await tester.tap(find.byKey(const ValueKey('nested-branch-confirm')));
        await tester.pumpAndSettle();
        expect(client.applied.single.source.oid, _commit);
        expect(
          find.byKey(const ValueKey('nested-branch-mobile/new')),
          findsOneWidget,
        );
        expect(tester.takeException(), isNull);
      },
    );
  }

  test(
    'linked checkout validates exact occupied refs and reviewed file paths',
    () async {
      final client = _LinkedCheckoutClient();
      final scope = await client.loadNestedGitScope('ws', 'packages/inner');
      final target = scope.displayBranches!.items.firstWhere(
        (row) => row.name == 'topic/feature',
      );
      final occupied = scope.displayBranches!.items.firstWhere(
        (row) => row.name == 'peer/occupied',
      );
      expect(scope.linkedBranchCheckoutSupported, isTrue);
      expect(
        validNestedBranchAction(
          scope,
          target,
          MobileNestedGitBranchAction.checkout,
          null,
        ),
        isTrue,
      );
      expect(
        validNestedBranchAction(
          scope,
          occupied,
          MobileNestedGitBranchAction.checkout,
          null,
        ),
        isFalse,
      );
      final review = await client.reviewNestedGitBranch(
        scope,
        target,
        MobileNestedGitBranchAction.checkout,
        null,
      );
      expect(review.changes.single['path'], 'note.txt');
      final receipt = <String, Object?>{
        ...review.request,
        'reviewToken': review.reviewToken,
        'applied': true,
        'resultBranch': target.name,
        'resultHeadOid': target.oid,
        'targetTreeOid': review.targetTreeOid,
        'changes': review.changes,
      };
      review.verifyApplied(receipt);
      expect(
        () => review.verifyApplied({...receipt, 'changes': []}),
        throwsFormatException,
      );
      expect(
        () => review.verifyApplied({...receipt, 'targetTreeOid': _commit}),
        throwsFormatException,
      );
      for (final invalid in [
        ['linked/mobile'],
        ['peer/occupied', 'peer/occupied'],
        [23],
      ]) {
        final raw = client.linkedJson('packages/inner')
          ..['linkedBranchCheckoutOccupied'] = invalid;
        expect(
          () => MobileNestedGitScope.parse(raw, 'ws', 'packages/inner'),
          throwsFormatException,
        );
      }
      client.dirty = true;
      final dirty = await client.loadNestedGitScope('ws', 'packages/inner');
      expect(
        validNestedBranchAction(
          dirty,
          target,
          MobileNestedGitBranchAction.checkout,
          null,
        ),
        isFalse,
      );
    },
  );

  testWidgets(
    'linked checkout marks occupied branches and confirms reviewed files',
    (tester) async {
      final client = _LinkedCheckoutClient();
      await _mount(tester, client, () => true);
      final entry = find.byKey(const ValueKey('nested-git-branches'));
      await tester.ensureVisible(entry);
      await tester.tap(entry);
      await tester.pumpAndSettle();
      expect(find.text('Local branches · Linked worktree'), findsOneWidget);
      expect(find.textContaining('Other worktree ·'), findsOneWidget);
      await tester.tap(
        find.byKey(const ValueKey('nested-branch-actions-peer/occupied')),
      );
      await tester.pumpAndSettle();
      final disabled = tester
          .widget<PopupMenuItem<MobileNestedGitBranchAction>>(
            find.widgetWithText(
              PopupMenuItem<MobileNestedGitBranchAction>,
              'Switch branch',
            ),
          );
      expect(disabled.enabled, isFalse);
      await tester.tapAt(const Offset(5, 5));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('nested-branch-actions-topic/feature')),
      );
      await tester.pumpAndSettle();
      expect(find.text('Rename branch'), findsNothing);
      expect(find.text('Delete merged branch'), findsNothing);
      await tester.tap(find.text('Switch branch'));
      await tester.pumpAndSettle();
      expect(find.text('Switch branch?'), findsOneWidget);
      expect(find.textContaining('modified: note.txt'), findsOneWidget);
      expect(client.applied, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-branch-confirm')));
      await tester.pumpAndSettle();
      expect(client.active, 'topic/feature');
      expect(client.applied.single.source.name, 'topic/feature');
      expect(
        tester
            .widget<ListTile>(
              find.byKey(const ValueKey('nested-branch-topic/feature')),
            )
            .selected,
        isTrue,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test('linked branch edit rejects occupied, protected, conflicting and unsupported refs', () async {
    final client = _LinkedBranchEditClient();
    final scope = await client.loadNestedGitScope('ws', 'packages/inner');
    MobileNestedGitBranch branch(MobileNestedGitScope value, String name) =>
        value.displayBranches!.items.firstWhere((row) => row.name == name);
    final source = branch(scope, 'topic/feature');
    expect(scope.linkedBranchEditSupported, isTrue);
    expect(
      validNestedBranchAction(
        scope,
        source,
        MobileNestedGitBranchAction.rename,
        'topic/renamed',
      ),
      isTrue,
    );
    for (final name in ['Main', 'peer/occupied', 'linked/mobile']) {
      final protected = branch(scope, name);
      expect(canEditNestedBranch(scope, protected), isFalse);
      expect(
        validNestedBranchAction(
          scope,
          protected,
          MobileNestedGitBranchAction.delete,
          null,
        ),
        isFalse,
      );
    }
    for (final name in [
      'MASTER',
      'topic',
      'TOPIC/FEATURE',
      'topic/feature/nested',
      'peer/occupied',
    ]) {
      expect(
        validNestedBranchAction(
          scope,
          source,
          MobileNestedGitBranchAction.rename,
          name,
        ),
        isFalse,
      );
    }
    final review = await client.reviewNestedGitBranch(
      scope,
      source,
      MobileNestedGitBranchAction.rename,
      'topic/renamed',
    );
    expect(review.request['inspectionToken'], scope.inspectionToken);
    expect(
      () => review.verifyApplied({
        ...review.request,
        'sourceOid': _head,
        'reviewToken': review.reviewToken,
        'applied': true,
        'resultBranch': scope.branch,
        'resultHeadOid': _head,
      }),
      throwsFormatException,
    );
    client.editSupported = false;
    final legacy = await client.loadNestedGitScope('ws', 'packages/inner');
    expect(
      validNestedBranchAction(
        legacy,
        source,
        MobileNestedGitBranchAction.delete,
        null,
      ),
      isFalse,
    );
    final invalid = client.linkedJson('packages/inner')
      ..['linkedBranchEditSupported'] = true
      ..remove('linkedBranchCheckoutOccupied');
    expect(
      () => MobileNestedGitScope.parse(invalid, 'ws', 'packages/inner'),
      throwsFormatException,
    );
  });

  testWidgets(
    'linked branch rename and merged deletion require confirmation and refresh',
    (tester) async {
      final client = _LinkedBranchEditClient();
      await _mount(tester, client, () => true);
      final entry = find.byKey(const ValueKey('nested-git-branches'));
      await tester.ensureVisible(entry);
      await tester.tap(entry);
      await tester.pumpAndSettle();
      Future<void> select(String name, String action) async {
        await tester.enterText(
          find.byKey(const ValueKey('nested-branch-search')),
          name,
        );
        await tester.pumpAndSettle();
        final menu = find.byKey(ValueKey('nested-branch-actions-$name'));
        await tester.ensureVisible(menu);
        await tester.pumpAndSettle();
        await tester.tap(menu);
        await tester.pumpAndSettle();
        await tester.tap(find.text(action));
        await tester.pumpAndSettle();
      }

      await select('topic/feature', 'Rename branch');
      await tester.enterText(
        find.byKey(const ValueKey('nested-branch-name')),
        'topic/renamed',
      );
      await tester.tap(find.text('Review'));
      await tester.pumpAndSettle();
      expect(find.text('Rename branch?'), findsOneWidget);
      expect(
        find.textContaining('preserving its commit and reflog'),
        findsOneWidget,
      );
      expect(client.applied, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-branch-confirm')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('nested-branch-topic/feature')),
        findsNothing,
      );
      await tester.enterText(
        find.byKey(const ValueKey('nested-branch-search')),
        'topic/renamed',
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('nested-branch-topic/renamed')),
        findsOneWidget,
      );
      client.refuseDelete = true;
      await select('topic/renamed', 'Delete merged branch');
      expect(find.textContaining('Branch review refused.'), findsOneWidget);
      expect(client.applied.length, 1);
      client.refuseDelete = false;
      await select('topic/renamed', 'Delete merged branch');
      expect(find.text('Delete merged branch?'), findsOneWidget);
      expect(
        find.textContaining('fully merged into the current HEAD'),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('nested-branch-confirm')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('nested-branch-topic/renamed')),
        findsNothing,
      );
      expect(client.applied.length, 2);
      expect(client.active, 'linked/mobile');
      expect(tester.takeException(), isNull);
    },
  );

  test('nested branch catalog validates current identity and old Host compatibility', () {
    final old = MobileNestedGitScope.parse(scopeJson(), 'ws', 'packages/inner');
    expect(old.localBranches, isNull);
    final scope = MobileNestedGitScope.parse(
      scopeJson()..['localBranches'] = _branchJson(),
      'ws',
      'packages/inner',
    );
    expect(scope.localBranches!.items.length, 2);
    expect(
      scope.localBranches!.items.where((item) => item.current).single.name,
      'main',
    );
    for (final invalid in [
      _branchJson()..['branch'] = 'outer',
      _branchJson()..['headOid'] = _commit,
      _branchJson()
        ..['items'] = [
          {'name': 'main', 'oid': _head, 'current': true},
          {'name': 'main', 'oid': _head, 'current': true},
        ],
      _branchJson()
        ..['items'] = [
          {'name': 'topic/feature', 'oid': _commit, 'current': true},
        ],
    ]) {
      expect(
        () => MobileNestedGitScope.parse(
          scopeJson()..['localBranches'] = invalid,
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
    }
  });

  testWidgets(
    'nested local branch list filters and retires when Host changes',
    (tester) async {
      final client = _Client()..includeBranches = true;
      var current = true;
      await _mount(tester, client, () => current);
      await tester.tap(find.byKey(const ValueKey('nested-git-branches')));
      await tester.pumpAndSettle();
      expect(find.text('Local branches · Read-only'), findsOneWidget);
      expect(find.byKey(const ValueKey('nested-branch-main')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('nested-branch-topic/feature')),
        findsOneWidget,
      );
      expect(find.textContaining('Current · '), findsOneWidget);
      await tester.enterText(
        find.byKey(const ValueKey('nested-branch-search')),
        'feature',
      );
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('nested-branch-main')), findsNothing);
      expect(
        find.byKey(const ValueKey('nested-branch-topic/feature')),
        findsOneWidget,
      );
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      await tester.pumpAndSettle();
      expect(
        find.text('Repository scope changed. Return to Source Control.'),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('nested-branch-topic/feature')),
        findsNothing,
      );
      expect(tester.takeException(), isNull);
    },
  );

  test('nested status and patches require exact root and change area', () {
    final scope = MobileNestedGitScope.parse(
      scopeJson(),
      'ws',
      'packages/inner',
    );
    expect(
      scope.changes(MobileGitDiffArea.staged).single.relativePath,
      'note.txt',
    );
    expect(
      scope.changes(MobileGitDiffArea.unstaged).single.relativePath,
      'note.txt',
    );
    expect(
      scope.changes(MobileGitDiffArea.untracked).single.relativePath,
      'new.txt',
    );
    expect(
      parseNestedGitPatch(
        patchJson(),
        scope,
        'note.txt',
        MobileGitDiffArea.staged,
      ).patch,
      contains('+inner'),
    );
    for (final change in <Map<String, Object?>>[
      {'workspaceId': 'other'},
      {'gitRoot': 'outer'},
      {'checkoutSupported': true},
      {'truncated': null},
      {
        'items': [
          {
            'relativePath': '../outside',
            'status': 'modified',
            'staged': true,
            'unstaged': false,
            'untracked': false,
          },
        ],
      },
    ]) {
      expect(
        () => MobileNestedGitScope.parse(
          scopeJson()..addAll(change),
          'ws',
          'packages/inner',
        ),
        throwsFormatException,
      );
    }
    for (final change in <Map<String, Object?>>[
      {'workspaceId': 'other'},
      {'gitRoot': 'outer'},
      {'area': 'unstaged'},
      {'relativePath': 'other.txt'},
      {'fullContext': true},
    ]) {
      expect(
        () => parseNestedGitPatch(
          patchJson()..addAll(change),
          scope,
          'note.txt',
          MobileGitDiffArea.staged,
        ),
        throwsFormatException,
      );
    }
    expect(
      () => parseNestedGitPatch(
        patchJson(),
        scope,
        'note.txt',
        MobileGitDiffArea.untracked,
      ),
      throwsFormatException,
    );
    expect(validNestedGitPath('../outside'), isFalse);
    expect(validNestedGitPath('packages/.git'), isFalse);
  });
  testWidgets(
    '320dp nested source control groups exact changes and opens selected patch without root mutations',
    (tester) async {
      final client = _Client();
      await _mount(tester, client, () => true);
      expect(client.statuses, ['packages/inner']);
      expect(find.text('/packages/inner'), findsOneWidget);
      expect(find.text('Nested repository · Read-only'), findsOneWidget);
      expect(find.byKey(const ValueKey('nested-git-branches')), findsNothing);
      expect(find.text('Staged · 1'), findsOneWidget);
      expect(find.text('Unstaged · 1'), findsOneWidget);
      final staged = find.byKey(const ValueKey('nested-git-staged-note.txt'));
      await tester.ensureVisible(staged);
      await tester.tap(staged);
      await tester.pumpAndSettle();
      expect(client.patches, [
        ('packages/inner', 'note.txt', MobileGitDiffArea.staged),
      ]);
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(find.text('/packages/inner · Staged'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('nested-git-workspace-root')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets('retired Host cannot display a late nested patch', (
    tester,
  ) async {
    final client = _Client()..pending = Completer<MobileWorkspaceFileDiff>();
    var current = true;
    await _mount(tester, client, () => current);
    await tester.tap(find.byKey(const ValueKey('nested-git-staged-note.txt')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    client.pending!.complete(
      parseNestedGitPatch(
        patchJson(),
        MobileNestedGitScope.parse(scopeJson(), 'ws', 'packages/inner'),
        'note.txt',
        MobileGitDiffArea.staged,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(MobileGitPatchView), findsNothing);
    expect(
      find.text('Repository scope changed. Return to Source Control.'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  test('reviewed nested Git writes bind exact selection, branch and immutable commit tree', () {
    final scope = MobileNestedGitScope.parse(
      scopeJson(),
      'ws',
      'packages/inner',
    );
    final review = MobileNestedGitStageReview.parse(
      _stageJson(scope, ['note.txt'], true),
      scope,
      ['note.txt'],
      true,
    );
    expect(review.paths, ['note.txt']);
    for (final change in <Map<String, Object?>>[
      {'gitRoot': 'outer'},
      {
        'relativePaths': ['new.txt'],
      },
      {'branch': 'other'},
      {'applied': true},
      {'reviewToken': 'bad'},
    ]) {
      expect(
        () => MobileNestedGitStageReview.parse(
          _stageJson(scope, ['note.txt'], true)..addAll(change),
          scope,
          ['note.txt'],
          true,
        ),
        throwsFormatException,
      );
    }
    expect(
      () => review.verifyApplied(
        _stageJson(scope, ['note.txt'], true, applied: true)
          ..['headOid'] = 'e' * 40,
      ),
      throwsFormatException,
    );
    review.verifyApplied(_stageJson(scope, ['note.txt'], true, applied: true));
    expect(
      validNestedGitStageSelection(scope, ['note.txt', 'note.txt'], true),
      isFalse,
    );
    expect(validNestedGitStageSelection(scope, ['new.txt'], false), isFalse);
    final preview = MobileNestedGitCommitPreview.parse(
      _previewJson(scope),
      scope,
    );
    expect(preview.paths, ['note.txt']);
    expect(preview.verifyCommit(_receiptJson(preview)), _commit);
    for (final change in <Map<String, Object?>>[
      {'gitRoot': 'outer'},
      {'parentOid': 'e' * 40},
      {'indexTreeOid': 'e' * 40},
      {'applied': false},
      {'reviewToken': 'e' * 64},
    ]) {
      expect(
        () => preview.verifyCommit(_receiptJson(preview)..addAll(change)),
        throwsFormatException,
      );
    }
    expect(
      () => MobileNestedGitCommitPreview.parse(
        _previewJson(scope)..['stagedFiles'] = 2,
        scope,
      ),
      throwsFormatException,
    );
  });

  testWidgets(
    'nested staging requires explicit review, refreshes success and blocks unknown results',
    (tester) async {
      final client = _WriteClient();
      await _mount(tester, client, () => true);
      final stage = find.byKey(
        const ValueKey('nested-stage-unstaged-note.txt'),
      );
      await tester.ensureVisible(stage);
      await tester.tap(stage);
      await tester.pumpAndSettle();
      expect(find.text('Stage selected files?'), findsOneWidget);
      expect(client.staged, isEmpty);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(client.staged, isEmpty);
      await tester.tap(stage);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Stage'));
      await tester.pumpAndSettle();
      expect(client.staged.single.$1, 'packages/inner');
      expect(client.staged.single.$2, ['note.txt']);
      expect(client.staged.single.$3, isTrue);
      expect(client.statuses.length, 2);
      client.failStage = true;
      final unstage = find.byKey(
        const ValueKey('nested-stage-staged-note.txt'),
      );
      await tester.ensureVisible(unstage);
      await tester.tap(unstage);
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(FilledButton, 'Unstage'));
      await tester.pumpAndSettle();
      expect(client.staged.length, 2);
      expect(find.textContaining('Staging result unconfirmed'), findsOneWidget);
      expect(tester.widget<IconButton>(unstage).onPressed, isNull);
      await tester.tap(find.byTooltip('Refresh nested repository'));
      await tester.pumpAndSettle();
      expect(tester.widget<IconButton>(unstage).onPressed, isNotNull);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'nested commit reviews staged path and confirmation without using outer root',
    (tester) async {
      final client = _WriteClient();
      final language = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(language.dispose);
      await _mount(tester, client, () => true, language: language);
      await tester.tap(find.byKey(const ValueKey('nested-git-commit')));
      await tester.pumpAndSettle();
      expect(client.previews, ['packages/inner']);
      final path = find.byKey(const ValueKey('nested-commit-path-note.txt'));
      await tester.ensureVisible(path);
      await tester.tap(path);
      await tester.pumpAndSettle();
      expect(client.commitPatches, ['note.txt']);
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      final message = find.byKey(const ValueKey('nested-commit-message'));
      await tester.ensureVisible(message);
      await tester.enterText(message, 'Nested review {branch}');
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      language.value = const Locale('zh', 'TW');
      await tester.pumpAndSettle();
      expect(find.text('Nested review {branch}'), findsOneWidget);
      expect(client.previews, ['packages/inner']);
      expect(client.commits, isEmpty);
      await tester.tap(find.byKey(const ValueKey('nested-commit-confirm')));
      await tester.pumpAndSettle();
      expect(client.commits, isEmpty);
      expect(find.text('Commit 巢狀儲存庫的暫存變更？'), findsOneWidget);
      expect(find.textContaining('/packages/inner\n分支：'), findsOneWidget);
      language.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.textContaining('/packages/inner\nブランチ：'), findsOneWidget);
      expect(find.widgetWithText(FilledButton, 'コミット'), findsOneWidget);
      expect(
        find.textContaining('\n\nNested review {branch}\n\n'),
        findsOneWidget,
      );
      expect(client.commits, isEmpty);
      language.value = const Locale('en');
      await tester.pumpAndSettle();
      expect(find.text('Commit nested staged changes?'), findsOneWidget);
      await tester.tap(find.widgetWithText(FilledButton, 'Commit'));
      await tester.pumpAndSettle();
      expect(client.commits, [('packages/inner', 'Nested review {branch}')]);
      expect(find.text('Committed dddddddddddd'), findsOneWidget);
      await tester.tap(find.text('Done'));
      await tester.pumpAndSettle();
      expect(client.statuses.length, 2);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Host replacement during stage review prevents confirmation', (
    tester,
  ) async {
    final client = _WriteClient()
      ..pendingReview = Completer<MobileNestedGitStageReview>();
    var current = true;
    await _mount(tester, client, () => current);
    final stage = find.byKey(const ValueKey('nested-stage-unstaged-note.txt'));
    await tester.ensureVisible(stage);
    await tester.tap(stage);
    await tester.pump();
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    final scope = MobileNestedGitScope.parse(
      scopeJson(),
      'ws',
      'packages/inner',
    );
    client.pendingReview!.complete(
      MobileNestedGitStageReview.parse(
        _stageJson(scope, ['note.txt'], true),
        scope,
        ['note.txt'],
        true,
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Stage selected files?'), findsNothing);
    expect(client.staged, isEmpty);
    expect(find.textContaining('Host or folder changed'), findsOneWidget);
  });
}
