import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_scope.dart';

const mobileGitScopeIntegrateCapability = 'mobileWorkspaceGitScopeIntegrateV1';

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
    this.summary,
  );
  final String? branch;
  final String oid, summary;
  final int parentCount;
}

class MobileNestedIntegrationCatalog {
  const MobileNestedIntegrationCatalog._(
    this.anchor,
    this.token,
    this.targets,
    this.clean,
    this.truncated,
    this.omitted,
  );
  final MobileNestedGitHistoryPage anchor;
  final String token;
  final List<MobileNestedIntegrationTarget> targets;
  final bool clean, truncated;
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
    );
  }
}

enum MobileNestedIntegrationAction { merge, cherryPick, revert }

enum MobileNestedConflictChoice { ours, theirs }

class MobileNestedIntegrationSelection {
  const MobileNestedIntegrationSelection._(
    this.catalog,
    this.action,
    this.target,
    this.mainline,
    this.choices,
  );
  final MobileNestedIntegrationCatalog catalog;
  final MobileNestedIntegrationAction action;
  final MobileNestedIntegrationTarget target;
  final int? mainline;
  final Map<String, MobileNestedConflictChoice> choices;

  static MobileNestedIntegrationSelection? select(
    MobileNestedIntegrationCatalog catalog,
    MobileNestedIntegrationAction action,
    MobileNestedIntegrationTarget target, {
    int? mainline,
  }) {
    if (!catalog.canIntegrate || !catalog.targets.contains(target)) return null;
    final needsMainline =
        action != MobileNestedIntegrationAction.merge && target.parentCount > 1;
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
    );
  }

  Map<String, Object?> get request => {
    ...MobileNestedIntegrationCatalog.request(catalog.anchor),
    'integrationToken': catalog.token,
    'action': action.name,
    'sourceBranch': target.branch,
    'targetOid': target.oid,
    'mainline': mainline,
    'resolutions': [
      for (final path in choices.keys.toList()..sort())
        {'path': path, 'choice': choices[path]!.name},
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
  );
  final String path;
  final bool resolvable;
  final String? base, ours, theirs;
  final MobileNestedConflictChoice? choice;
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

class MobileNestedIntegrationReview {
  const MobileNestedIntegrationReview._(
    this.selection,
    this.token,
    this.result,
    this.treeOid,
    this.conflicts,
    this.changes,
    this.canApply,
    this._plan,
  );
  final MobileNestedIntegrationSelection selection;
  final String token, result;
  final String? treeOid;
  final List<MobileNestedIntegrationConflict> conflicts;
  final List<MobileNestedIntegrationChange> changes;
  final bool canApply;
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
      if (row['choice'] != choice?.name ||
          (choice != null && row['resolvable'] != true)) {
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
      frozen,
    );
  }

  MobileNestedIntegrationSelection resolve(
    Map<String, MobileNestedConflictChoice> choices,
  ) {
    if (choices.keys.any(
      (path) => !conflicts.any((c) => c.path == path && c.resolvable),
    )) {
      throw const FormatException('Select only reviewed simple conflicts.');
    }
    return MobileNestedIntegrationSelection._(
      selection.catalog,
      selection.action,
      selection.target,
      selection.mainline,
      Map.unmodifiable(choices),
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
        (result == 'fastForward'
            ? head != selection.target.oid
            : head == selection.catalog.anchor.scope.localBranches?.headOid)) {
      throw const FormatException('Nested integration receipt differs.');
    }
    return head as String;
  }
}
