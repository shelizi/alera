import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_scope.dart';

const mobileGitScopeIntegrateCapability = 'mobileWorkspaceGitScopeIntegrateV1';
const mobileGitScopeRecoveryCapability = 'mobileWorkspaceGitScopeRecoveryV1';
const mobileGitScopeRewriteCapability = 'mobileWorkspaceGitScopeRewriteV1';
const mobileGitScopeRemoteIntegrateCapability =
    'mobileWorkspaceGitScopeRemoteIntegrateV1';
const maxNestedConflictTextBytes = 16 * 1024;

bool validNestedConflictText(String text) =>
    !text.contains('\u0000') &&
    utf8.encode(text).length <= maxNestedConflictTextBytes;

bool _oid(Object? value) =>
    value is String && RegExp(r'^[a-f0-9]{40}$').hasMatch(value);
bool _token(Object? value) =>
    value is String && RegExp(r'^[a-f0-9]{64}$').hasMatch(value);

bool _equal(Object? a, Object? b) {
  if (a is List && b is List) {
    return a.length == b.length &&
        List.generate(a.length, (i) => _equal(a[i], b[i])).every((v) => v);
  }
  if (a is Map && b is Map) {
    return a.length == b.length &&
        a.entries.every(
          (entry) =>
              b.containsKey(entry.key) && _equal(entry.value, b[entry.key]),
        );
  }
  return a == b;
}

bool _same(Map<String, Object?> raw, Map<String, Object?> expected) =>
    expected.entries.every(
      (entry) =>
          raw.containsKey(entry.key) && _equal(raw[entry.key], entry.value),
    );

class MobileNestedIntegrationTarget {
  const MobileNestedIntegrationTarget._(
    this.branch,
    this.oid,
    this.parentCount,
    this.summary, {
    this.isRemote = false,
  });
  final String? branch;
  final String oid, summary;
  final int parentCount;
  final bool isRemote;
}

class MobileNestedIntegrationCatalog {
  const MobileNestedIntegrationCatalog._(
    this.anchor,
    this.token,
    this.targets,
    this.clean,
    this.truncated,
    this.omitted,
    this.canReset,
    this.remoteComplete,
  );
  final MobileNestedGitHistoryPage anchor;
  final String token;
  final List<MobileNestedIntegrationTarget> targets;
  final bool clean, truncated;
  final bool canReset;
  final bool remoteComplete;
  final int omitted;
  bool get canIntegrate => clean && !truncated && omitted == 0;

  static Map<String, Object?> request(MobileNestedGitHistoryPage anchor) =>
      nestedHistoryAnchor(anchor.scope, anchor.scopeToken);

  factory MobileNestedIntegrationCatalog.parse(
    Map<String, Object?> raw,
    MobileNestedGitHistoryPage anchor,
  ) {
    final rows = raw['items'];
    final scope = anchor.scope;
    if (!_same(raw, request(anchor)) ||
        !_token(raw['integrationToken']) ||
        scope.branch == null ||
        scope.detachedHead ||
        raw['branch'] != scope.branch ||
        raw['headOid'] != scope.localBranches?.headOid ||
        raw['clean'] is! bool ||
        (raw.containsKey('canReset') && raw['canReset'] is! bool) ||
        (raw['canReset'] == false && raw['clean'] == true) ||
        raw['truncated'] is! bool ||
        raw['omitted'] is! int ||
        (raw['omitted'] as int) < 0 ||
        (raw['omitted'] as int) > 512 ||
        rows is! List ||
        rows.length > 512) {
      throw const FormatException('Nested integration targets differ.');
    }
    final targets = <MobileNestedIntegrationTarget>[];
    final names = <String>{};
    for (final row in rows) {
      if (row is! Map ||
          row['name'] is! String ||
          !validNestedGitTagName(row['name'] as String) ||
          row['name'] == scope.branch ||
          !_oid(row['oid']) ||
          !names.add(row['name'] as String) ||
          row['parentCount'] is! int ||
          (row['parentCount'] as int) < 0 ||
          row['summary'] is! String ||
          utf8.encode(row['summary'] as String).length > 1200 ||
          !(scope.localBranches?.items.any(
                (b) =>
                    !b.current && b.name == row['name'] && b.oid == row['oid'],
              ) ??
              false)) {
        throw const FormatException('Invalid nested integration target.');
      }
      targets.add(
        MobileNestedIntegrationTarget._(
          row['name'] as String,
          row['oid'] as String,
          row['parentCount'] as int,
          row['summary'] as String,
        ),
      );
    }
    final remoteItems = raw['remoteItems'];
    final remoteComplete = raw['remoteComplete'];
    if (raw.containsKey('remoteItems') || raw.containsKey('remoteComplete')) {
      if (remoteItems is! List ||
          remoteItems.length > 512 ||
          remoteComplete is! bool) {
        throw const FormatException('Invalid remote integration targets.');
      }
      final remoteNames = <String>{};
      for (final row in remoteItems) {
        if (row is! Map ||
            row['name'] is! String ||
            !validNestedGitTagName(row['name'] as String) ||
            !(row['name'] as String).contains('/') ||
            !remoteNames.add(row['name'] as String) ||
            !_oid(row['oid']) ||
            row['parentCount'] is! int ||
            (row['parentCount'] as int) < 0 ||
            row['summary'] is! String ||
            utf8.encode(row['summary'] as String).length > 1200) {
          throw const FormatException(
            'Invalid remote-tracking integration target.',
          );
        }
        if (remoteComplete) {
          targets.add(
            MobileNestedIntegrationTarget._(
              row['name'] as String,
              row['oid'] as String,
              row['parentCount'] as int,
              row['summary'] as String,
              isRemote: true,
            ),
          );
        }
      }
    }
    for (final commit in anchor.items) {
      targets.add(
        MobileNestedIntegrationTarget._(
          null,
          commit.oid,
          commit.parentCount,
          commit.summary,
        ),
      );
    }
    return MobileNestedIntegrationCatalog._(
      anchor,
      raw['integrationToken'] as String,
      List.unmodifiable(targets),
      raw['clean'] as bool,
      raw['truncated'] as bool,
      raw['omitted'] as int,
      (raw['canReset'] ?? raw['clean']) as bool,
      remoteComplete == true,
    );
  }
}

enum MobileNestedIntegrationAction {
  merge,
  cherryPick,
  revert,
  resetSoft,
  resetMixed,
  resetHard,
  rebase,
  dropCommit;

  bool get isReset => const {resetSoft, resetMixed, resetHard}.contains(this);
  bool get isRewrite => isReset || this == rebase || this == dropCommit;
  bool get requiresMainline => this == cherryPick || this == revert;
  bool canUse(MobileNestedIntegrationCatalog catalog) =>
      (this == resetSoft || this == resetMixed)
      ? catalog.canReset && !catalog.truncated && catalog.omitted == 0
      : catalog.canIntegrate;
  bool supportsTarget(MobileNestedIntegrationTarget target) => target.isRemote
      ? this == merge || this == rebase
      : this != dropCommit ||
            (target.branch == null && target.parentCount == 1);
}

enum MobileNestedConflictChoice { ours, theirs, manual }

class MobileNestedIntegrationSelection {
  const MobileNestedIntegrationSelection._(
    this.catalog,
    this.action,
    this.target,
    this.mainline,
    this.choices,
    this.manualContents,
  );
  final MobileNestedIntegrationCatalog catalog;
  final MobileNestedIntegrationAction action;
  final MobileNestedIntegrationTarget target;
  final int? mainline;
  final Map<String, MobileNestedConflictChoice> choices;
  final Map<String, String> manualContents;

  static MobileNestedIntegrationSelection? select(
    MobileNestedIntegrationCatalog catalog,
    MobileNestedIntegrationAction action,
    MobileNestedIntegrationTarget target, {
    int? mainline,
  }) {
    if (!action.canUse(catalog) ||
        !catalog.targets.contains(target) ||
        !action.supportsTarget(target) ||
        (target.isRemote && !catalog.remoteComplete)) {
      return null;
    }
    final needsMainline = action.requiresMainline && target.parentCount > 1;
    if (needsMainline
        ? mainline == null || mainline < 1 || mainline > target.parentCount
        : mainline != null) {
      return null;
    }
    return MobileNestedIntegrationSelection._(
      catalog,
      action,
      target,
      mainline,
      const {},
      const {},
    );
  }

  Map<String, Object?> get request => {
    ...MobileNestedIntegrationCatalog.request(catalog.anchor),
    'integrationToken': catalog.token,
    'action': action.name,
    'sourceBranch': target.branch,
    if (target.isRemote) 'sourceRemote': true,
    'targetOid': target.oid,
    'mainline': mainline,
    'resolutions': [
      for (final path in choices.keys.toList()..sort())
        {
          'path': path,
          'choice': choices[path]!.name,
          if (choices[path] == MobileNestedConflictChoice.manual)
            'content': manualContents[path],
        },
    ],
  };
}

class MobileNestedIntegrationConflict {
  const MobileNestedIntegrationConflict._(
    this.path,
    this.resolvable,
    this.base,
    this.ours,
    this.theirs,
    this.choice,
    this.manualEditable,
  );
  final String path;
  final bool resolvable;
  final String? base, ours, theirs;
  final MobileNestedConflictChoice? choice;
  final bool manualEditable;
}

class MobileNestedIntegrationChange {
  const MobileNestedIntegrationChange._(
    this.path,
    this.status,
    this.oldOid,
    this.newOid,
  );
  final String path, status, oldOid, newOid;
}

class MobileNestedRewriteReplay {
  const MobileNestedRewriteReplay(this.oldOid, this.newOid, this.summary);
  final String oldOid, newOid, summary;
}

class MobileNestedRewritePlan {
  const MobileNestedRewritePlan._(
    this.previousHeadOid,
    this.newHeadOid,
    this.baseOid,
    this.droppedOid,
    this.replayed,
    this.blockedCommitOid,
    this.blockedReason,
    this.blockedPaths,
    this.preservesIndex,
    this.preservesWorkingFiles,
    this.indexChanges,
    this.reviewedPaths,
  );
  final String previousHeadOid, baseOid;
  final String? newHeadOid, droppedOid, blockedCommitOid, blockedReason;
  final List<MobileNestedRewriteReplay> replayed;
  final List<String> blockedPaths, reviewedPaths;
  final bool preservesIndex, preservesWorkingFiles;
  final List<MobileNestedIntegrationChange> indexChanges;

  static List<String> _paths(Object? raw, int limit) {
    if (raw is! List || raw.length > limit) {
      throw const FormatException('Invalid rewrite paths.');
    }
    final paths = <String>[];
    final seen = <String>{};
    for (final path in raw) {
      if (path is! String || !validNestedGitPath(path) || !seen.add(path)) {
        throw const FormatException('Invalid rewrite path.');
      }
      paths.add(path);
    }
    return List.unmodifiable(paths);
  }

  factory MobileNestedRewritePlan.parse(
    Object? raw,
    MobileNestedIntegrationSelection selection,
    String result,
    bool canApply,
    List<MobileNestedIntegrationChange> changes,
  ) {
    final action = selection.action;
    final head = selection.catalog.anchor.scope.localBranches?.headOid;
    final target = selection.target.oid;
    if (raw is! Map ||
        raw['previousHeadOid'] != head ||
        !_oid(raw['previousHeadOid']) ||
        !_oid(raw['baseOid']) ||
        (canApply ? !_oid(raw['newHeadOid']) : raw['newHeadOid'] != null) ||
        (action == MobileNestedIntegrationAction.dropCommit
            ? raw['droppedOid'] != target
            : raw['droppedOid'] != null || raw['baseOid'] != target) ||
        raw['preservesIndex'] !=
            (action == MobileNestedIntegrationAction.resetSoft) ||
        raw['preservesWorkingFiles'] !=
            (action == MobileNestedIntegrationAction.resetSoft ||
                action == MobileNestedIntegrationAction.resetMixed) ||
        raw['replayed'] is! List ||
        raw['indexChanges'] is! List) {
      throw const FormatException('Invalid rewrite review.');
    }
    final replayRows = raw['replayed'] as List;
    final indexRows = raw['indexChanges'] as List;
    if (replayRows.length > 50 ||
        indexRows.length > 200 ||
        (action.isReset && replayRows.isNotEmpty) ||
        (!canApply && indexRows.isNotEmpty) ||
        (raw['preservesIndex'] == true && indexRows.isNotEmpty)) {
      throw const FormatException('Invalid rewrite bounds.');
    }
    final oldIds = <String>{};
    final newIds = <String>{};
    final replayed = <MobileNestedRewriteReplay>[];
    for (final row in replayRows) {
      if (row is! Map ||
          !_oid(row['oldOid']) ||
          !_oid(row['newOid']) ||
          !oldIds.add(row['oldOid'] as String) ||
          !newIds.add(row['newOid'] as String) ||
          row['summary'] is! String ||
          utf8.encode(row['summary'] as String).length > 1200) {
        throw const FormatException('Invalid replayed commit.');
      }
      replayed.add(
        MobileNestedRewriteReplay(
          row['oldOid'] as String,
          row['newOid'] as String,
          row['summary'] as String,
        ),
      );
    }
    final reviewedPaths = _paths(raw['reviewedPaths'], 200);
    String? blockedCommit, blockedReason;
    List<String> blockedPaths = const [];
    final blocked = raw['blocked'];
    if (result == 'rewriteBlocked') {
      if (blocked is! Map ||
          !_oid(blocked['commitOid']) ||
          !const {'conflict', 'emptyCommit'}.contains(blocked['reason']) ||
          oldIds.contains(blocked['commitOid'])) {
        throw const FormatException('Invalid blocked replay.');
      }
      blockedCommit = blocked['commitOid'] as String;
      blockedReason = blocked['reason'] as String;
      blockedPaths = _paths(blocked['paths'], 50);
      if ((blockedReason == 'conflict') != blockedPaths.isNotEmpty ||
          !reviewedPaths.toSet().containsAll(blockedPaths)) {
        throw const FormatException('Invalid blocked paths.');
      }
    } else if (blocked != null) {
      throw const FormatException('Unexpected blocked replay.');
    }
    final indexChanges = <MobileNestedIntegrationChange>[];
    final paths = <String>{};
    for (final row in indexRows) {
      if (row is! Map ||
          row['path'] is! String ||
          !validNestedGitPath(row['path'] as String) ||
          !paths.add(row['path'] as String) ||
          !const {'added', 'deleted', 'modified'}.contains(row['status']) ||
          !_oid(row['oldOid']) ||
          !_oid(row['newOid'])) {
        throw const FormatException('Invalid rewrite index change.');
      }
      indexChanges.add(
        MobileNestedIntegrationChange._(
          row['path'] as String,
          row['status'] as String,
          row['oldOid'] as String,
          row['newOid'] as String,
        ),
      );
    }
    if (!reviewedPaths.toSet().containsAll([
          ...paths,
          ...changes.map((c) => c.path),
        ]) ||
        (canApply &&
            raw['newHeadOid'] !=
                (replayed.isEmpty ? raw['baseOid'] : replayed.last.newOid))) {
      throw const FormatException(
        'Rewrite target differs from reviewed result.',
      );
    }
    if (action == MobileNestedIntegrationAction.dropCommit) {
      final commits = selection.catalog.anchor.items.where(
        (c) => c.oid == target,
      );
      if (commits.length != 1 || commits.single.firstParent != raw['baseOid']) {
        throw const FormatException(
          'Drop parent differs from reviewed history.',
        );
      }
    }
    return MobileNestedRewritePlan._(
      raw['previousHeadOid'] as String,
      raw['newHeadOid'] as String?,
      raw['baseOid'] as String,
      raw['droppedOid'] as String?,
      List.unmodifiable(replayed),
      blockedCommit,
      blockedReason,
      blockedPaths,
      raw['preservesIndex'] as bool,
      raw['preservesWorkingFiles'] as bool,
      List.unmodifiable(indexChanges),
      reviewedPaths,
    );
  }
}

class MobileNestedIntegrationReview {
  const MobileNestedIntegrationReview._(
    this.selection,
    this.token,
    this.result,
    this.treeOid,
    this.conflicts,
    this.changes,
    this.canApply,
    this.rewrite,
    this._plan,
  );
  final MobileNestedIntegrationSelection selection;
  final String token, result;
  final String? treeOid;
  final List<MobileNestedIntegrationConflict> conflicts;
  final List<MobileNestedIntegrationChange> changes;
  final bool canApply;
  final MobileNestedRewritePlan? rewrite;
  final Map<String, Object?> _plan;

  factory MobileNestedIntegrationReview.parse(
    Map<String, Object?> raw,
    MobileNestedIntegrationSelection selection,
  ) {
    final plan = raw['plan'];
    if (!_same(raw, selection.request) ||
        !_token(raw['reviewToken']) ||
        raw['applied'] != false ||
        raw['resultHeadOid'] !=
            selection.catalog.anchor.scope.localBranches?.headOid ||
        plan is! Map ||
        plan['result'] is! String ||
        plan['canApply'] is! bool ||
        plan['conflicts'] is! List ||
        plan['changes'] is! List) {
      throw const FormatException('Nested integration review differs.');
    }
    final result = plan['result'] as String;
    final expectedResults = switch (selection.action) {
      MobileNestedIntegrationAction.merge => const {
        'upToDate',
        'fastForward',
        'mergeCommit',
        'conflict',
      },
      MobileNestedIntegrationAction.cherryPick => const {
        'cherryPick',
        'noChanges',
        'conflict',
      },
      MobileNestedIntegrationAction.revert => const {
        'revert',
        'noChanges',
        'conflict',
      },
      MobileNestedIntegrationAction.resetSoft => const {
        'resetSoft',
        'noChanges',
      },
      MobileNestedIntegrationAction.resetMixed => const {
        'resetMixed',
        'noChanges',
      },
      MobileNestedIntegrationAction.resetHard => const {
        'resetHard',
        'noChanges',
      },
      MobileNestedIntegrationAction.rebase => const {
        'rebase',
        'upToDate',
        'rewriteBlocked',
      },
      MobileNestedIntegrationAction.dropCommit => const {
        'dropCommit',
        'rewriteBlocked',
      },
    };
    final canApply = plan['canApply'] as bool;
    final tree = plan['treeOid'];
    if (!expectedResults.contains(result) ||
        canApply !=
            const {
              'fastForward',
              'mergeCommit',
              'cherryPick',
              'revert',
              'resetSoft',
              'resetMixed',
              'resetHard',
              'rebase',
              'dropCommit',
            }.contains(result) ||
        (canApply ? !_oid(tree) : tree != null)) {
      throw const FormatException('Invalid nested integration result.');
    }
    final conflictRows = plan['conflicts'] as List;
    final changeRows = plan['changes'] as List;
    if (conflictRows.length > 50 ||
        changeRows.length > 200 ||
        (!canApply && changeRows.isNotEmpty)) {
      throw const FormatException('Nested integration exceeds review bounds.');
    }
    final conflicts = <MobileNestedIntegrationConflict>[];
    final seen = <String>{};
    var previewBytes = 0;
    for (final row in conflictRows) {
      if (row is! Map ||
          row['path'] is! String ||
          !validNestedGitPath(row['path'] as String) ||
          !seen.add(row['path'] as String) ||
          row['resolvable'] is! bool) {
        throw const FormatException('Invalid nested conflict.');
      }
      final path = row['path'] as String;
      final choice = selection.choices[path];
      final editable = row['manualEditable'] == true;
      if (row['choice'] != choice?.name ||
          (choice != null && row['resolvable'] != true) ||
          (row.containsKey('manualEditable') &&
              row['manualEditable'] is! bool) ||
          (editable &&
              (row['resolvable'] != true ||
                  row['ours'] is! String ||
                  row['theirs'] is! String)) ||
          (choice == MobileNestedConflictChoice.manual
              ? !editable || row['content'] != selection.manualContents[path]
              : row.containsKey('content'))) {
        throw const FormatException('Nested conflict choice differs.');
      }
      for (final key in ['base', 'ours', 'theirs']) {
        final content = row[key];
        if (content != null) {
          if (content is! String ||
              row['resolvable'] != true ||
              content.contains('\u0000') ||
              utf8.encode(content).length > 16 * 1024) {
            throw const FormatException('Invalid nested conflict content.');
          }
          previewBytes += utf8.encode(content).length;
        }
      }
      conflicts.add(
        MobileNestedIntegrationConflict._(
          path,
          row['resolvable'] as bool,
          row['base'] as String?,
          row['ours'] as String?,
          row['theirs'] as String?,
          choice,
          editable,
        ),
      );
    }
    if (previewBytes > 512 * 1024 ||
        selection.choices.keys.any((path) => !seen.contains(path)) ||
        (result == 'conflict') != conflicts.any((c) => c.choice == null) ||
        (canApply && conflicts.any((c) => !c.resolvable || c.choice == null))) {
      throw const FormatException('Inconsistent nested conflicts.');
    }
    final changes = <MobileNestedIntegrationChange>[];
    seen.clear();
    for (final row in changeRows) {
      if (row is! Map ||
          row['path'] is! String ||
          !validNestedGitPath(row['path'] as String) ||
          !seen.add(row['path'] as String) ||
          !const {'added', 'deleted', 'modified'}.contains(row['status']) ||
          !_oid(row['oldOid']) ||
          !_oid(row['newOid'])) {
        throw const FormatException('Invalid nested integration change.');
      }
      changes.add(
        MobileNestedIntegrationChange._(
          row['path'] as String,
          row['status'] as String,
          row['oldOid'] as String,
          row['newOid'] as String,
        ),
      );
    }
    if (selection.action.isRewrite && conflicts.isNotEmpty ||
        !selection.action.isRewrite && plan.containsKey('rewrite')) {
      throw const FormatException('Unexpected rewrite metadata.');
    }
    final rewrite = selection.action.isRewrite
        ? MobileNestedRewritePlan.parse(
            plan['rewrite'],
            selection,
            result,
            canApply,
            changes,
          )
        : null;
    // Freeze the exact plan from the trusted, validated fields. Receipt must
    // reproduce it byte-for-byte in meaning, not just echo a token.
    final frozen = Map<String, Object?>.from(
      jsonDecode(jsonEncode(plan)) as Map,
    );
    return MobileNestedIntegrationReview._(
      selection,
      raw['reviewToken'] as String,
      result,
      tree as String?,
      List.unmodifiable(conflicts),
      List.unmodifiable(changes),
      canApply,
      rewrite,
      frozen,
    );
  }

  MobileNestedIntegrationSelection resolve(
    Map<String, MobileNestedConflictChoice> choices, {
    Map<String, String> manualContents = const {},
  }) {
    if (choices.keys.any(
      (path) => !conflicts.any((c) => c.path == path && c.resolvable),
    )) {
      throw const FormatException('Select only reviewed simple conflicts.');
    }
    if (manualContents.keys.any(
          (path) => choices[path] != MobileNestedConflictChoice.manual,
        ) ||
        choices.entries.any(
          (entry) =>
              entry.value == MobileNestedConflictChoice.manual &&
              (!conflicts.any((c) => c.path == entry.key && c.manualEditable) ||
                  !manualContents.containsKey(entry.key) ||
                  !validNestedConflictText(manualContents[entry.key]!)),
        ) ||
        manualContents.values.fold<int>(
              0,
              (sum, text) => sum + utf8.encode(text).length,
            ) >
            512 * 1024) {
      throw const FormatException('Invalid manual conflict content.');
    }
    return MobileNestedIntegrationSelection._(
      selection.catalog,
      selection.action,
      selection.target,
      selection.mainline,
      Map.unmodifiable(choices),
      Map.unmodifiable(manualContents),
    );
  }

  Map<String, Object?> get applyRequest {
    if (!canApply) {
      throw StateError('Resolve all conflicts before applying.');
    }
    return {...selection.request, 'expectedToken': token, 'confirmed': true};
  }

  String verifyReceipt(Map<String, Object?> raw) {
    final head = raw['resultHeadOid'];
    if (!canApply ||
        !_same(raw, selection.request) ||
        raw['reviewToken'] != token ||
        raw['applied'] != true ||
        !_equal(raw['plan'], _plan) ||
        !_oid(head) ||
        (rewrite != null
            ? head != rewrite!.newHeadOid
            : result == 'fastForward'
            ? head != selection.target.oid
            : head == selection.catalog.anchor.scope.localBranches?.headOid)) {
      throw const FormatException('Nested integration receipt differs.');
    }
    return head as String;
  }
}

class MobileNestedRecoveryConflict {
  const MobileNestedRecoveryConflict._(
    this.path,
    this.base,
    this.ours,
    this.theirs,
    this.working,
    this.workingSha256,
    this.editable,
  );
  final String path;
  final String? base, ours, theirs, working, workingSha256;
  final bool editable;
}

class MobileNestedRecoverySnapshot {
  const MobileNestedRecoverySnapshot._(
    this.operation,
    this.targetOid,
    this.conflicts,
    this.paths,
    this.canContinue,
    this.canAbort,
    this.message,
    this._raw,
  );
  final String operation, message;
  final String? targetOid;
  final List<MobileNestedRecoveryConflict> conflicts;
  final List<String> paths;
  final bool canContinue, canAbort;
  final Map<String, Object?> _raw;
  bool get active =>
      const {'merge', 'cherryPick', 'revert'}.contains(operation);

  factory MobileNestedRecoverySnapshot.parse(Object? raw) {
    if (raw is! Map ||
        !const {
          'clean',
          'merge',
          'cherryPick',
          'revert',
          'unsupported',
        }.contains(raw['operation']) ||
        raw['conflicts'] is! List ||
        raw['paths'] is! List ||
        raw['canContinue'] is! bool ||
        raw['canAbort'] is! bool ||
        raw['message'] is! String ||
        utf8.encode(raw['message'] as String).length > 64 * 1024 ||
        (raw['message'] as String).contains('\u0000')) {
      throw const FormatException('Invalid nested recovery snapshot.');
    }
    final active = const {
      'merge',
      'cherryPick',
      'revert',
    }.contains(raw['operation']);
    final rows = raw['conflicts'] as List, pathRows = raw['paths'] as List;
    if (rows.length > 50 ||
        pathRows.length > 200 ||
        (active
            ? !_oid(raw['targetOid'])
            : raw['targetOid'] != null ||
                  rows.isNotEmpty ||
                  pathRows.isNotEmpty ||
                  raw['canContinue'] == true ||
                  raw['canAbort'] == true ||
                  raw['message'] != '') ||
        (rows.isNotEmpty && raw['canContinue'] == true)) {
      throw const FormatException('Inconsistent nested recovery snapshot.');
    }
    final paths = <String>[];
    for (final path in pathRows) {
      if (path is! String ||
          !validNestedGitPath(path) ||
          paths.contains(path)) {
        throw const FormatException('Invalid recovery path.');
      }
      paths.add(path);
    }
    final conflicts = <MobileNestedRecoveryConflict>[];
    final seen = <String>{};
    var totalBytes = 0;
    for (final row in rows) {
      if (row is! Map ||
          row['path'] is! String ||
          !paths.contains(row['path']) ||
          !seen.add(row['path'] as String) ||
          row['editable'] is! bool ||
          row['resolvable'] is! bool ||
          row['manualEditable'] is! bool) {
        throw const FormatException('Invalid recovery conflict.');
      }
      for (final key in ['base', 'ours', 'theirs', 'working']) {
        final value = row[key];
        if (value != null) {
          if (value is! String || !validNestedConflictText(value)) {
            throw const FormatException('Invalid recovery conflict content.');
          }
          totalBytes += utf8.encode(value).length;
        }
      }
      final editable = row['editable'] as bool;
      if (editable
          ? row['resolvable'] != true ||
                row['manualEditable'] != true ||
                row['ours'] is! String ||
                row['theirs'] is! String ||
                row['working'] is! String ||
                !_token(row['workingSha256'])
          : row['working'] != null || row['workingSha256'] != null) {
        throw const FormatException('Invalid recovery editable conflict.');
      }
      conflicts.add(
        MobileNestedRecoveryConflict._(
          row['path'] as String,
          row['base'] as String?,
          row['ours'] as String?,
          row['theirs'] as String?,
          row['working'] as String?,
          row['workingSha256'] as String?,
          editable,
        ),
      );
    }
    if (totalBytes > 1024 * 1024) {
      throw const FormatException('Recovery previews exceed limits.');
    }
    return MobileNestedRecoverySnapshot._(
      raw['operation'] as String,
      raw['targetOid'] as String?,
      List.unmodifiable(conflicts),
      List.unmodifiable(paths),
      raw['canContinue'] as bool,
      raw['canAbort'] as bool,
      raw['message'] as String,
      Map<String, Object?>.from(jsonDecode(jsonEncode(raw)) as Map),
    );
  }
}

class MobileNestedRecoveryState {
  const MobileNestedRecoveryState._(this.anchor, this.token, this.snapshot);
  final MobileNestedGitHistoryPage anchor;
  final String token;
  final MobileNestedRecoverySnapshot snapshot;
  static Map<String, Object?> request(MobileNestedGitHistoryPage anchor) =>
      nestedHistoryAnchor(anchor.scope, anchor.scopeToken);

  factory MobileNestedRecoveryState.parse(
    Map<String, Object?> raw,
    MobileNestedGitHistoryPage anchor,
  ) {
    if (!_same(raw, request(anchor)) ||
        !_token(raw['recoveryToken']) ||
        anchor.scope.branch == null ||
        anchor.scope.detachedHead) {
      throw const FormatException('Nested recovery scope differs.');
    }
    return MobileNestedRecoveryState._(
      anchor,
      raw['recoveryToken'] as String,
      MobileNestedRecoverySnapshot.parse(raw['state']),
    );
  }
}

enum MobileNestedRecoveryAction { resolve, continueOperation, abort }

class MobileNestedRecoverySelection {
  const MobileNestedRecoverySelection._(
    this.state,
    this.action,
    this.conflict,
    this.choice,
    this.content,
    this.message,
  );
  final MobileNestedRecoveryState state;
  final MobileNestedRecoveryAction action;
  final MobileNestedRecoveryConflict? conflict;
  final MobileNestedConflictChoice? choice;
  final String? content, message;
  static MobileNestedRecoverySelection? resolve(
    MobileNestedRecoveryState state,
    MobileNestedRecoveryConflict conflict,
    MobileNestedConflictChoice choice, {
    String? content,
  }) {
    if (!state.snapshot.active ||
        !state.snapshot.conflicts.contains(conflict) ||
        !conflict.editable ||
        (choice == MobileNestedConflictChoice.manual
            ? content == null || !validNestedConflictText(content)
            : content != null)) {
      return null;
    }
    return MobileNestedRecoverySelection._(
      state,
      MobileNestedRecoveryAction.resolve,
      conflict,
      choice,
      content,
      null,
    );
  }

  static MobileNestedRecoverySelection? continueOperation(
    MobileNestedRecoveryState state,
    String message,
  ) {
    if (!state.snapshot.canContinue ||
        message.trim().isEmpty ||
        message.contains('\u0000') ||
        utf8.encode(message).length > 64 * 1024) {
      return null;
    }
    return MobileNestedRecoverySelection._(
      state,
      MobileNestedRecoveryAction.continueOperation,
      null,
      null,
      null,
      message,
    );
  }

  static MobileNestedRecoverySelection? abort(
    MobileNestedRecoveryState state,
  ) => state.snapshot.canAbort
      ? MobileNestedRecoverySelection._(
          state,
          MobileNestedRecoveryAction.abort,
          null,
          null,
          null,
          null,
        )
      : null;
  Map<String, Object?> get request => {
    ...MobileNestedRecoveryState.request(state.anchor),
    'recoveryToken': state.token,
    'action': action == MobileNestedRecoveryAction.continueOperation
        ? 'continue'
        : action.name,
    'path': conflict?.path,
    'choice': choice?.name,
    'content': content,
    'message': message,
  };
  Map<String, Object?> get plan => switch (action) {
    MobileNestedRecoveryAction.resolve => {
      'path': conflict!.path,
      'choice': choice!.name,
      'content': switch (choice!) {
        MobileNestedConflictChoice.manual => content,
        MobileNestedConflictChoice.ours => conflict!.ours,
        MobileNestedConflictChoice.theirs => conflict!.theirs,
      },
      'workingSha256': conflict!.workingSha256,
    },
    MobileNestedRecoveryAction.continueOperation => {'message': message},
    MobileNestedRecoveryAction.abort => {'paths': state.snapshot.paths},
  };
}

class MobileNestedRecoveryReview {
  const MobileNestedRecoveryReview._(this.selection, this.token);
  final MobileNestedRecoverySelection selection;
  final String token;
  factory MobileNestedRecoveryReview.parse(
    Map<String, Object?> raw,
    MobileNestedRecoverySelection selection,
  ) {
    if (!_same(raw, selection.request) ||
        !_token(raw['reviewToken']) ||
        raw['applied'] != false ||
        !_equal(raw['plan'], selection.plan) ||
        !_equal(raw['state'], selection.state.snapshot._raw) ||
        raw['resultHeadOid'] !=
            selection.state.anchor.scope.localBranches?.headOid) {
      throw const FormatException('Nested recovery review differs.');
    }
    return MobileNestedRecoveryReview._(
      selection,
      raw['reviewToken'] as String,
    );
  }
  Map<String, Object?> get applyRequest => {
    ...selection.request,
    'expectedToken': token,
    'confirmed': true,
  };
  MobileNestedRecoveryReceipt verifyReceipt(Map<String, Object?> raw) {
    final head = raw['resultHeadOid'];
    if (!_same(raw, selection.request) ||
        raw['reviewToken'] != token ||
        raw['applied'] != true ||
        !_equal(raw['plan'], selection.plan) ||
        !_oid(head) ||
        (selection.action == MobileNestedRecoveryAction.continueOperation
            ? head == selection.state.anchor.scope.localBranches?.headOid
            : head != selection.state.anchor.scope.localBranches?.headOid)) {
      throw const FormatException('Nested recovery receipt differs.');
    }
    final snapshot = MobileNestedRecoverySnapshot.parse(raw['state']);
    if (selection.action == MobileNestedRecoveryAction.resolve) {
      if (snapshot.operation != selection.state.snapshot.operation ||
          snapshot.targetOid != selection.state.snapshot.targetOid ||
          snapshot.conflicts.any((c) => c.path == selection.conflict!.path) ||
          !_equal(
            (snapshot._raw['conflicts'] as List),
            (selection.state.snapshot._raw['conflicts'] as List)
                .where(
                  (row) => (row as Map)['path'] != selection.conflict!.path,
                )
                .toList(),
          )) {
        throw const FormatException('Unexpected recovery conflicts.');
      }
    } else if (snapshot.operation != 'clean') {
      throw const FormatException('Git operation remains in progress.');
    }
    return MobileNestedRecoveryReceipt(head as String, snapshot);
  }
}

class MobileNestedRecoveryReceipt {
  const MobileNestedRecoveryReceipt(this.headOid, this.snapshot);
  final String headOid;
  final MobileNestedRecoverySnapshot snapshot;
}
