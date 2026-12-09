import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';

const mobileGitScopeReadCapability = 'mobileWorkspaceGitScopeReadV1';
const mobileGitScopeLinkedReadCapability =
    'mobileWorkspaceGitScopeLinkedReadV1';
const mobileGitScopeWriteCapability = 'mobileWorkspaceGitScopeWriteV1';
const mobileGitScopeBranchCapability = 'mobileWorkspaceGitScopeBranchV1';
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

enum MobileNestedGitKind { independent, linkedWorktree, submodule }

const mobileGitScopeLinkedIndexCapability =
    'mobileWorkspaceGitScopeLinkedIndexV1';
const mobileGitScopeLinkedCommitCapability =
    'mobileWorkspaceGitScopeLinkedCommitV1';

class MobileNestedGitScope {
  const MobileNestedGitScope._(
    this.workspaceId,
    this.gitRoot,
    this.branch,
    this.detachedHead,
    this.items,
    this.truncated,
    this.localBranches,
    this.kind,
    this.metadataOwner,
    this.gitlinkOid,
    this.inspectionToken,
    this.linkedIndexSupported,
    this.linkedCommitSupported,
    this.parentHeadOidForUnstage,
    this.parentHeadGitlinkOidForUnstage,
    this.submoduleCheckoutSupported,
    this.linkedLocalBranches,
    this.linkedBranchCreateSupported,
    this.linkedBranchCheckoutOccupied,
    this.linkedBranchEditSupported,
  );
  final String workspaceId;
  final String gitRoot;
  final String? branch;
  final bool detachedHead;
  final List<MobileWorkspaceGitStatusEntry> items;
  final bool truncated;
  final MobileNestedGitBranchCatalog? localBranches;
  final MobileNestedGitKind kind;
  final String? metadataOwner, gitlinkOid, inspectionToken;
  final bool linkedIndexSupported, linkedCommitSupported;
  final String? parentHeadOidForUnstage, parentHeadGitlinkOidForUnstage;
  final bool submoduleCheckoutSupported;

  /// Shared local refs. Creation additionally requires a verified inspection
  /// anchor; the legacy identity catalog remains unchanged.
  final MobileNestedGitBranchCatalog? linkedLocalBranches;
  final bool linkedBranchCreateSupported;
  final List<String>? linkedBranchCheckoutOccupied;
  final bool linkedBranchEditSupported;
  bool get linkedBranchCheckoutSupported =>
      linkedBranchCheckoutOccupied != null;
  MobileNestedGitBranchCatalog? get displayBranches =>
      readOnly ? linkedLocalBranches : localBranches;
  bool get readOnly => kind != MobileNestedGitKind.independent;
  bool get canStage =>
      readOnly ? linkedIndexSupported : branch != null && !detachedHead;
  bool get canCommit =>
      branch != null && !detachedHead && (!readOnly || linkedCommitSupported);
  Map<String, Object?> get writeAnchor => {
    'workspaceId': workspaceId,
    'gitRoot': gitRoot,
    if (readOnly) ...{
      'inspectionToken': inspectionToken,
      'expectedBranch': branch,
      'expectedHeadOid': localBranches?.headOid,
    },
  };

  factory MobileNestedGitScope.parse(
    Map<String, Object?> raw,
    String workspaceId,
    String gitRoot,
  ) {
    final items = raw['items'];
    final branch = raw['branch'];
    final kind = switch (raw['rootKind']) {
      null || 'independent' => MobileNestedGitKind.independent,
      'linkedWorktree' => MobileNestedGitKind.linkedWorktree,
      'submodule' => MobileNestedGitKind.submodule,
      _ => throw const FormatException('Unknown nested Git root kind.'),
    };
    final owner = raw['metadataOwner'];
    final gitlink = raw['gitlinkOid'];
    final inspection = raw['inspectionToken'];
    final linkedIndex = raw['linkedIndexSupported'] ?? false;
    final linkedCommit = raw['linkedCommitSupported'] ?? false;
    final parentUnstage = raw['parentGitlinkUnstage'];
    final checkout = raw['submoduleCheckoutSupported'] ?? false;
    if (checkout is! bool ||
        (kind != MobileNestedGitKind.submodule &&
            (parentUnstage != null || checkout)) ||
        (parentUnstage != null &&
            (parentUnstage is! Map ||
                parentUnstage.length != 2 ||
                !_nestedGitOid(parentUnstage['parentHeadOid']) ||
                !_nestedGitOid(parentUnstage['parentHeadGitlinkOid']) ||
                parentUnstage['parentHeadGitlinkOid'] == gitlink))) {
      throw const FormatException('Invalid parent gitlink actions.');
    }
    if (linkedIndex is! bool ||
        linkedCommit is! bool ||
        (kind == MobileNestedGitKind.independent &&
            (linkedIndex || linkedCommit)) ||
        (linkedCommit &&
            (!linkedIndex || branch == null || raw['detachedHead'] != false))) {
      throw const FormatException('Invalid linked staged-write capability.');
    }
    if (kind == MobileNestedGitKind.independent
        ? owner != null || gitlink != null || inspection != null
        : owner is! String ||
              (owner.isNotEmpty && !validNestedGitPath(owner)) ||
              owner == gitRoot ||
              (owner.isNotEmpty && owner.startsWith('$gitRoot/')) ||
              !_nestedGitToken(inspection) ||
              (kind == MobileNestedGitKind.submodule
                  ? !_nestedGitOid(gitlink) ||
                        (owner.isNotEmpty && !gitRoot.startsWith('$owner/'))
                  : gitlink != null)) {
      throw const FormatException('Invalid linked Git metadata.');
    }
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
    final localBranches = raw['localBranches'] == null
        ? null
        : MobileNestedGitBranchCatalog.parse(raw['localBranches'], branch);
    if (kind != MobileNestedGitKind.independent &&
        (localBranches?.headOid == null ||
            localBranches!.truncated ||
            localBranches.items.any((item) => !item.current) ||
            (raw['detachedHead'] == true) != (branch == null))) {
      throw const FormatException('Invalid linked Git checkout identity.');
    }
    final linkedLocalBranches = raw['linkedLocalBranches'] == null
        ? null
        : MobileNestedGitBranchCatalog.parse(
            raw['linkedLocalBranches'],
            branch,
          );
    if (linkedLocalBranches != null &&
        (kind == MobileNestedGitKind.independent ||
            linkedLocalBranches.headOid != localBranches?.headOid)) {
      throw const FormatException('Invalid linked Git branch catalog.');
    }
    final linkedBranchCreate = raw['linkedBranchCreateSupported'] ?? false;
    if (linkedBranchCreate is! bool ||
        (linkedBranchCreate &&
            (kind == MobileNestedGitKind.independent ||
                linkedLocalBranches?.truncated != false ||
                !linkedIndex))) {
      throw const FormatException('Invalid linked branch creation capability.');
    }
    final occupied = raw['linkedBranchCheckoutOccupied'];
    final occupiedBranches = <String>[];
    if (occupied != null) {
      if (kind != MobileNestedGitKind.linkedWorktree ||
          !linkedBranchCreate ||
          branch is! String ||
          raw['detachedHead'] != false ||
          occupied is! List ||
          occupied.length > 257) {
        throw const FormatException('Invalid linked checkout capability.');
      }
      final seenBranches = <String>{};
      for (final name in occupied) {
        if (name is! String ||
            !_nestedGitBranch(name) ||
            !seenBranches.add(name) ||
            name.toLowerCase() == branch.toLowerCase()) {
          throw const FormatException('Invalid occupied worktree branch.');
        }
        occupiedBranches.add(name);
      }
    }
    final linkedBranchEdit = raw['linkedBranchEditSupported'] ?? false;
    if (linkedBranchEdit is! bool || (linkedBranchEdit && occupied == null)) {
      throw const FormatException('Invalid linked branch edit capability.');
    }
    if (checkout &&
        (!linkedIndex ||
            localBranches?.headOid == null ||
            localBranches!.headOid == gitlink ||
            parsed.isNotEmpty)) {
      throw const FormatException(
        'Invalid recorded submodule checkout capability.',
      );
    }
    return MobileNestedGitScope._(
      workspaceId,
      gitRoot,
      branch as String?,
      raw['detachedHead'] as bool,
      List.unmodifiable(parsed),
      raw['truncated'] as bool,
      localBranches,
      kind,
      owner as String?,
      gitlink as String?,
      inspection as String?,
      linkedIndex,
      linkedCommit,
      parentUnstage == null
          ? null
          : (parentUnstage as Map)['parentHeadOid'] as String,
      parentUnstage == null
          ? null
          : (parentUnstage as Map)['parentHeadGitlinkOid'] as String,
      checkout,
      linkedLocalBranches,
      linkedBranchCreate,
      occupied == null ? null : List.unmodifiable(occupiedBranches),
      linkedBranchEdit,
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

class MobileNestedGitBranch {
  const MobileNestedGitBranch(this.name, this.oid, this.current);
  final String name;
  final String oid;
  final bool current;
}

/// Optional response extension, so a newer phone can still inspect older Hosts.
class MobileNestedGitBranchCatalog {
  const MobileNestedGitBranchCatalog._(
    this.headOid,
    this.items,
    this.truncated,
  );
  final String? headOid;
  final List<MobileNestedGitBranch> items;
  final bool truncated;

  factory MobileNestedGitBranchCatalog.parse(Object? raw, Object? branch) {
    if (raw is! Map ||
        raw['branch'] != branch ||
        (raw['headOid'] != null && !_nestedGitOid(raw['headOid'])) ||
        (branch != null && !_nestedGitOid(raw['headOid'])) ||
        raw['truncated'] is! bool ||
        raw['items'] is! List ||
        (raw['items'] as List).length > 512) {
      throw const FormatException('Invalid nested branch catalog');
    }
    final items = <MobileNestedGitBranch>[];
    final names = <String>{};
    for (final item in raw['items'] as List) {
      if (item is! Map ||
          !_nestedGitBranch(item['name']) ||
          !_nestedGitOid(item['oid']) ||
          !names.add(item['name'] as String) ||
          item['current'] != (item['name'] == branch) ||
          (item['current'] == true && item['oid'] != raw['headOid'])) {
        throw const FormatException('Invalid nested branch entry');
      }
      items.add(
        MobileNestedGitBranch(
          item['name'] as String,
          item['oid'] as String,
          item['current'] as bool,
        ),
      );
    }
    if (branch != null &&
        raw['truncated'] == false &&
        !names.contains(branch)) {
      throw const FormatException('Current nested branch missing');
    }
    return MobileNestedGitBranchCatalog._(
      raw['headOid'] as String?,
      List.unmodifiable(items),
      raw['truncated'] as bool,
    );
  }
}

enum MobileNestedGitBranchAction { create, checkout, rename, delete }

bool _protectedLocalBranch(String name) =>
    const {'head', 'main', 'master'}.contains(name.toLowerCase());

bool canEditNestedBranch(
  MobileNestedGitScope scope,
  MobileNestedGitBranch source,
) {
  if (source.current || _protectedLocalBranch(source.name)) return false;
  if (!scope.readOnly) return true;
  return scope.linkedBranchEditSupported &&
      scope.branch != null &&
      !scope.detachedHead &&
      source.name.toLowerCase() != scope.branch!.toLowerCase() &&
      !scope.linkedBranchCheckoutOccupied!.any(
        (name) => name.toLowerCase() == source.name.toLowerCase(),
      );
}

bool validNestedBranchAction(
  MobileNestedGitScope scope,
  MobileNestedGitBranch source,
  MobileNestedGitBranchAction action,
  String? destination,
) {
  final catalog = scope.displayBranches;
  if ((scope.readOnly &&
          !(action == MobileNestedGitBranchAction.create &&
                  scope.linkedBranchCreateSupported ||
              action == MobileNestedGitBranchAction.checkout &&
                  scope.linkedBranchCheckoutSupported ||
              (action == MobileNestedGitBranchAction.rename ||
                      action == MobileNestedGitBranchAction.delete) &&
                  canEditNestedBranch(scope, source))) ||
      catalog == null ||
      catalog.truncated ||
      (!scope.readOnly && (scope.detachedHead || scope.branch == null)) ||
      !_nestedGitOid(catalog.headOid) ||
      !validMobileLocalBranchName(source.name) ||
      !catalog.items.any(
        (item) =>
            item.name == source.name &&
            item.oid == source.oid &&
            item.current == source.current,
      )) {
    return false;
  }
  if (action == MobileNestedGitBranchAction.checkout) {
    return destination == null &&
        !source.current &&
        !scope.truncated &&
        scope.items.isEmpty &&
        (!scope.readOnly ||
            (scope.branch != null &&
                !scope.detachedHead &&
                source.name.toLowerCase() != scope.branch!.toLowerCase() &&
                !scope.linkedBranchCheckoutOccupied!.any(
                  (name) => name.toLowerCase() == source.name.toLowerCase(),
                )));
  }
  if ((action == MobileNestedGitBranchAction.rename ||
          action == MobileNestedGitBranchAction.delete) &&
      !canEditNestedBranch(scope, source)) {
    return false;
  }
  if (action == MobileNestedGitBranchAction.create ||
      action == MobileNestedGitBranchAction.rename) {
    return destination != null &&
        validMobileLocalBranchName(destination) &&
        (!scope.readOnly ||
            action != MobileNestedGitBranchAction.rename ||
            (!_protectedLocalBranch(destination) &&
                !scope.linkedBranchCheckoutOccupied!.any(
                  (name) => name.toLowerCase() == destination.toLowerCase(),
                ))) &&
        !catalog.items.any((item) {
          if (!scope.readOnly) return item.name == destination;
          final name = item.name.toLowerCase();
          final proposed = destination.toLowerCase();
          return name == proposed ||
              name.startsWith('$proposed/') ||
              proposed.startsWith('$name/');
        });
  }
  return destination == null;
}

class MobileNestedGitBranchReview {
  MobileNestedGitBranchReview._(
    this.scope,
    this.action,
    this.source,
    this.destination,
    this.request,
    this.reviewToken,
    this.targetTreeOid,
    this.changes,
  );
  final MobileNestedGitScope scope;
  final MobileNestedGitBranchAction action;
  final MobileNestedGitBranch source;
  final String? destination;
  final Map<String, Object?> request;
  final String reviewToken;
  final String? targetTreeOid;
  final List<Map<String, Object?>> changes;

  static List<Map<String, Object?>> _parseCheckoutChanges(Object? raw) {
    if (raw is! List || raw.length > maxScopedGitStatusItems) {
      throw const FormatException('Invalid linked checkout changes.');
    }
    final seen = <String>{};
    return List.unmodifiable(
      raw.map((row) {
        if (row is! Map ||
            row.length != 4 ||
            row['path'] is! String ||
            !validNestedGitPath(row['path'] as String) ||
            !seen.add(row['path'] as String) ||
            !const {'added', 'deleted', 'modified'}.contains(row['status']) ||
            !_nestedGitOid(row['oldOid']) ||
            !_nestedGitOid(row['newOid'])) {
          throw const FormatException('Invalid linked checkout path.');
        }
        return Map<String, Object?>.unmodifiable(
          Map<String, Object?>.from(row),
        );
      }),
    );
  }

  static Map<String, Object?> buildRequest(
    MobileNestedGitScope scope,
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
    String? destination,
  ) {
    if (!validNestedBranchAction(scope, source, action, destination)) {
      throw ArgumentError('Invalid nested local branch selection.');
    }
    return {
      'workspaceId': scope.workspaceId,
      'gitRoot': scope.gitRoot,
      'action': action.name,
      'expectedBranch': scope.branch,
      'expectedHeadOid': scope.localBranches!.headOid,
      'sourceBranch': source.name,
      'sourceOid': source.oid,
      'newBranch': destination,
      if (scope.readOnly) 'inspectionToken': scope.inspectionToken,
    };
  }

  factory MobileNestedGitBranchReview.parse(
    Map<String, Object?> raw,
    MobileNestedGitScope scope,
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
    String? destination,
  ) {
    final request = buildRequest(scope, source, action, destination);
    final linkedCheckout =
        scope.readOnly && action == MobileNestedGitBranchAction.checkout;
    if (raw.length != request.length + (linkedCheckout ? 6 : 4) ||
        !request.entries.every(
          (entry) =>
              raw.containsKey(entry.key) && raw[entry.key] == entry.value,
        ) ||
        raw['applied'] != false ||
        raw['resultBranch'] != scope.branch ||
        raw['resultHeadOid'] != scope.localBranches!.headOid ||
        !_nestedGitToken(raw['reviewToken']) ||
        (linkedCheckout && !_nestedGitOid(raw['targetTreeOid']))) {
      throw const FormatException('Nested branch review differs');
    }
    return MobileNestedGitBranchReview._(
      scope,
      action,
      source,
      destination,
      Map.unmodifiable(request),
      raw['reviewToken'] as String,
      linkedCheckout ? raw['targetTreeOid'] as String : null,
      linkedCheckout ? _parseCheckoutChanges(raw['changes']) : const [],
    );
  }

  void verifyApplied(Map<String, Object?> raw) {
    final checkout = action == MobileNestedGitBranchAction.checkout;
    final linkedCheckout = scope.readOnly && checkout;
    if (raw.length != request.length + (linkedCheckout ? 6 : 4) ||
        !request.entries.every(
          (entry) =>
              raw.containsKey(entry.key) && raw[entry.key] == entry.value,
        ) ||
        raw['applied'] != true ||
        raw['reviewToken'] != reviewToken ||
        raw['resultBranch'] != (checkout ? source.name : scope.branch) ||
        raw['resultHeadOid'] !=
            (checkout ? source.oid : scope.localBranches!.headOid) ||
        (linkedCheckout && raw['targetTreeOid'] != targetTreeOid)) {
      throw const FormatException('Nested branch receipt differs');
    }
    if (linkedCheckout) {
      final actual = _parseCheckoutChanges(raw['changes']);
      if (actual.length != changes.length ||
          !List.generate(changes.length, (i) => i).every(
            (i) => changes[i].entries.every(
              (entry) =>
                  actual[i].containsKey(entry.key) &&
                  actual[i][entry.key] == entry.value,
            ),
          )) {
        throw const FormatException('Linked checkout receipt paths differ.');
      }
    }
  }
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
      (scope.readOnly && raw['inspectionToken'] != scope.inspectionToken) ||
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
) =>
    raw['workspaceId'] == scope.workspaceId &&
    raw['gitRoot'] == scope.gitRoot &&
    (!scope.readOnly || raw['inspectionToken'] == scope.inspectionToken);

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
    scope.canStage &&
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

const mobileGitScopeGitlinkCapability = 'mobileWorkspaceGitScopeGitlinkV1';
const mobileGitScopeGitlinkUnstageCapability =
    'mobileWorkspaceGitScopeGitlinkUnstageV1';
const mobileGitScopeSubmoduleCheckoutCapability =
    'mobileWorkspaceGitScopeSubmoduleCheckoutV1';

/// Only the verified stage-0 gitlink in the parent index may be changed.
class MobileNestedGitlinkReview {
  const MobileNestedGitlinkReview._(
    this.scope,
    this.parentRoot,
    this.relativePath,
    this.parentBranch,
    this.parentHeadOid,
    this.parentHeadGitlinkOid,
    this.previousGitlinkOid,
    this.newGitlinkOid,
    this.token,
    this.unstage,
  );
  final MobileNestedGitScope scope;
  final String parentRoot,
      relativePath,
      parentHeadOid,
      previousGitlinkOid,
      newGitlinkOid,
      token;
  final String? parentBranch, parentHeadGitlinkOid;
  final bool unstage;

  static bool canReview(MobileNestedGitScope scope, {bool unstage = false}) =>
      scope.kind == MobileNestedGitKind.submodule &&
      scope.metadataOwner != null &&
      _nestedGitToken(scope.inspectionToken) &&
      _nestedGitOid(scope.gitlinkOid) &&
      _nestedGitOid(scope.localBranches?.headOid) &&
      (unstage
          ? _nestedGitOid(scope.parentHeadOidForUnstage) &&
                _nestedGitOid(scope.parentHeadGitlinkOidForUnstage) &&
                scope.gitlinkOid != scope.parentHeadGitlinkOidForUnstage
          : scope.gitlinkOid != scope.localBranches?.headOid);

  static Map<String, Object?> request(
    MobileNestedGitScope scope, {
    bool unstage = false,
  }) {
    if (!canReview(scope, unstage: unstage)) {
      throw ArgumentError(
        'Select a verified submodule with a different recorded gitlink.',
      );
    }
    return {
      ...scope.writeAnchor,
      'expectedGitlinkOid': scope.gitlinkOid,
      if (unstage) ...{
        'action': 'unstage',
        'expectedParentHeadOid': scope.parentHeadOidForUnstage,
        'expectedParentHeadGitlinkOid': scope.parentHeadGitlinkOidForUnstage,
      },
    };
  }

  static bool _matches(
    Map<String, Object?> raw,
    MobileNestedGitScope scope,
    bool unstage,
  ) => request(scope, unstage: unstage).entries.every(
    (entry) => raw.containsKey(entry.key) && raw[entry.key] == entry.value,
  );

  factory MobileNestedGitlinkReview.parse(
    Map<String, Object?> raw,
    MobileNestedGitScope scope, {
    bool unstage = false,
  }) {
    final plan = raw['plan'];
    final parent = scope.metadataOwner;
    final relative = parent == null || parent.isEmpty
        ? scope.gitRoot
        : scope.gitRoot.substring(parent.length + 1);
    if (!canReview(scope, unstage: unstage) ||
        !_matches(raw, scope, unstage) ||
        raw['applied'] != false ||
        raw['newInspectionToken'] != null ||
        !_nestedGitToken(raw['reviewToken']) ||
        plan is! Map ||
        plan.length != 7 ||
        plan['parentRoot'] != parent ||
        plan['relativePath'] != relative ||
        !validNestedGitPath(relative) ||
        !plan.containsKey('parentBranch') ||
        (plan['parentBranch'] != null &&
            !_nestedGitBranch(plan['parentBranch'])) ||
        !_nestedGitOid(plan['parentHeadOid']) ||
        !plan.containsKey('parentHeadGitlinkOid') ||
        (plan['parentHeadGitlinkOid'] != null &&
            !_nestedGitOid(plan['parentHeadGitlinkOid'])) ||
        plan['previousGitlinkOid'] != scope.gitlinkOid ||
        (unstage
            ? plan['parentHeadOid'] != scope.parentHeadOidForUnstage ||
                  plan['parentHeadGitlinkOid'] !=
                      scope.parentHeadGitlinkOidForUnstage ||
                  plan['newGitlinkOid'] != scope.parentHeadGitlinkOidForUnstage
            : plan['newGitlinkOid'] != scope.localBranches!.headOid)) {
      throw const FormatException('Parent gitlink review differs.');
    }
    return MobileNestedGitlinkReview._(
      scope,
      parent!,
      relative,
      plan['parentBranch'] as String?,
      plan['parentHeadOid'] as String,
      plan['parentHeadGitlinkOid'] as String?,
      scope.gitlinkOid!,
      (unstage
          ? scope.parentHeadGitlinkOidForUnstage
          : scope.localBranches!.headOid)!,
      raw['reviewToken'] as String,
      unstage,
    );
  }

  Map<String, Object?> get plan => {
    'parentRoot': parentRoot,
    'relativePath': relativePath,
    'parentBranch': parentBranch,
    'parentHeadOid': parentHeadOid,
    'parentHeadGitlinkOid': parentHeadGitlinkOid,
    'previousGitlinkOid': previousGitlinkOid,
    'newGitlinkOid': newGitlinkOid,
  };
  Map<String, Object?> get applyRequest => {
    ...request(scope, unstage: unstage),
    'expectedToken': token,
    'confirmed': true,
  };

  String verifyReceipt(Map<String, Object?> raw) {
    final actual = raw['plan'];
    if (!_matches(raw, scope, unstage) ||
        raw['applied'] != true ||
        raw['reviewToken'] != token ||
        !_nestedGitToken(raw['newInspectionToken']) ||
        raw['newInspectionToken'] == scope.inspectionToken ||
        actual is! Map ||
        actual.length != plan.length ||
        !plan.entries.every(
          (entry) =>
              actual.containsKey(entry.key) && actual[entry.key] == entry.value,
        )) {
      throw const FormatException('Parent gitlink receipt differs.');
    }
    return raw['newInspectionToken'] as String;
  }
}

/// A recorded submodule checkout is always detached; it never updates the
/// parent's index or the previous local branch.
class MobileNestedSubmoduleCheckoutReview {
  const MobileNestedSubmoduleCheckoutReview._(
    this.scope,
    this.token,
    this.parentBranch,
    this.parentHeadOid,
    this.targetTreeOid,
    this.retainedRef,
    this.retainedOid,
    this.changes,
  );
  final MobileNestedGitScope scope;
  final String token, parentHeadOid, targetTreeOid;
  final String? parentBranch, retainedRef, retainedOid;
  final List<Map<String, Object?>> changes;
  String get previousHeadOid => scope.localBranches!.headOid!;
  String get targetOid => scope.gitlinkOid!;

  static bool canReview(MobileNestedGitScope scope) =>
      scope.kind == MobileNestedGitKind.submodule &&
      scope.submoduleCheckoutSupported &&
      scope.linkedIndexSupported &&
      scope.items.isEmpty &&
      !scope.truncated &&
      _nestedGitToken(scope.inspectionToken) &&
      _nestedGitOid(scope.gitlinkOid) &&
      _nestedGitOid(scope.localBranches?.headOid) &&
      scope.gitlinkOid != scope.localBranches?.headOid;

  static Map<String, Object?> request(MobileNestedGitScope scope) {
    if (!canReview(scope)) {
      throw ArgumentError('Select a clean verified submodule.');
    }
    return {
      ...scope.writeAnchor,
      'expectedGitlinkOid': scope.gitlinkOid,
      'action': 'checkoutRecorded',
    };
  }

  static bool _matches(Map<String, Object?> raw, MobileNestedGitScope scope) =>
      request(scope).entries.every(
        (entry) => raw.containsKey(entry.key) && raw[entry.key] == entry.value,
      );

  factory MobileNestedSubmoduleCheckoutReview.parse(
    Map<String, Object?> raw,
    MobileNestedGitScope scope,
  ) {
    final plan = raw['plan'];
    if (!canReview(scope) ||
        !_matches(raw, scope) ||
        raw['applied'] != false ||
        raw['newInspectionToken'] != null ||
        !_nestedGitToken(raw['reviewToken']) ||
        plan is! Map ||
        plan.length != 10 ||
        plan['parentRoot'] != scope.metadataOwner ||
        !plan.containsKey('parentBranch') ||
        (plan['parentBranch'] != null &&
            !_nestedGitBranch(plan['parentBranch'])) ||
        !_nestedGitOid(plan['parentHeadOid']) ||
        plan['previousHeadOid'] != scope.localBranches!.headOid ||
        plan['targetOid'] != scope.gitlinkOid ||
        !_nestedGitOid(plan['targetTreeOid']) ||
        plan['detached'] != true ||
        !plan.containsKey('retainedRef') ||
        !plan.containsKey('retainedOid') ||
        plan['changes'] is! List ||
        (plan['changes'] as List).length > maxScopedGitStatusItems) {
      throw const FormatException(
        'Recorded submodule checkout review differs.',
      );
    }
    final retained = plan['retainedRef'], retainedOid = plan['retainedOid'];
    if (scope.branch != null) {
      if (retained != 'refs/heads/${scope.branch}' ||
          retainedOid != scope.localBranches!.headOid) {
        throw const FormatException(
          'Previous submodule branch is not retained.',
        );
      }
    } else if (retained == null
        ? retainedOid != null
        : retained is! String ||
              !_nestedGitOid(retainedOid) ||
              !((retained.startsWith('refs/heads/') &&
                      _nestedGitBranch(retained.substring(11))) ||
                  (retained.startsWith('refs/tags/') &&
                      _nestedGitBranch(retained.substring(10))))) {
      throw const FormatException('Invalid retained submodule ref.');
    }
    final seen = <String>{};
    final changes = <Map<String, Object?>>[];
    for (final row in plan['changes'] as List) {
      if (row is! Map ||
          row.length != 4 ||
          row['path'] is! String ||
          !validNestedGitPath(row['path'] as String) ||
          !seen.add(row['path'] as String) ||
          !const {'added', 'deleted', 'modified'}.contains(row['status']) ||
          !_nestedGitOid(row['oldOid']) ||
          !_nestedGitOid(row['newOid'])) {
        throw const FormatException('Invalid recorded checkout path.');
      }
      changes.add(
        Map<String, Object?>.unmodifiable(Map<String, Object?>.from(row)),
      );
    }
    return MobileNestedSubmoduleCheckoutReview._(
      scope,
      raw['reviewToken'] as String,
      plan['parentBranch'] as String?,
      plan['parentHeadOid'] as String,
      plan['targetTreeOid'] as String,
      retained as String?,
      retainedOid as String?,
      List.unmodifiable(changes),
    );
  }

  Map<String, Object?> get plan => {
    'parentRoot': scope.metadataOwner,
    'parentBranch': parentBranch,
    'parentHeadOid': parentHeadOid,
    'previousHeadOid': previousHeadOid,
    'targetOid': targetOid,
    'targetTreeOid': targetTreeOid,
    'detached': true,
    'retainedRef': retainedRef,
    'retainedOid': retainedOid,
    'changes': changes,
  };
  Map<String, Object?> get applyRequest => {
    ...request(scope),
    'expectedToken': token,
    'confirmed': true,
  };

  String verifyReceipt(Map<String, Object?> raw) {
    final actual = raw['plan'];
    if (!_matches(raw, scope) ||
        raw['applied'] != true ||
        raw['reviewToken'] != token ||
        !_nestedGitToken(raw['newInspectionToken']) ||
        raw['newInspectionToken'] == scope.inspectionToken ||
        actual is! Map ||
        actual.length != plan.length ||
        !plan.entries
            .where((entry) => entry.key != 'changes')
            .every(
              (entry) =>
                  actual.containsKey(entry.key) &&
                  actual[entry.key] == entry.value,
            ) ||
        actual['changes'] is! List ||
        (actual['changes'] as List).length != changes.length) {
      throw const FormatException(
        'Recorded submodule checkout receipt differs.',
      );
    }
    final actualChanges = actual['changes'] as List;
    for (var i = 0; i < changes.length; i++) {
      final row = actualChanges[i];
      if (row is! Map ||
          row.length != changes[i].length ||
          !changes[i].entries.every(
            (entry) =>
                row.containsKey(entry.key) && row[entry.key] == entry.value,
          )) {
        throw const FormatException(
          'Recorded submodule checkout paths differ.',
        );
      }
    }
    return raw['newInspectionToken'] as String;
  }
}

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
  final String? branch;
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
        (scope.branch != null && !_nestedGitBranch(raw['branch'])) ||
        (scope.readOnly && raw['headOid'] != scope.localBranches?.headOid) ||
        !_nestedGitOid(raw['headOid']) ||
        !_nestedGitToken(raw['reviewToken'])) {
      throw const FormatException('Nested Git stage review differs');
    }
    return MobileNestedGitStageReview._(
      scope,
      List.unmodifiable(paths),
      stage,
      raw['branch'] as String?,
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
        !scope.canCommit ||
        raw['branch'] != scope.branch ||
        !_nestedGitBranch(raw['branch']) ||
        !_nestedGitOid(raw['headOid']) ||
        (scope.readOnly && raw['headOid'] != scope.localBranches?.headOid) ||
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
