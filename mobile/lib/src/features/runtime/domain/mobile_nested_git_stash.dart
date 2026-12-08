import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_nested_git_scope.dart';

const mobileGitScopeStashCapability = 'mobileWorkspaceGitScopeStashV1';

bool _oid(Object? value) =>
    value is String && RegExp(r'^[a-f0-9]{40}$').hasMatch(value);
bool _token(Object? value) =>
    value is String && RegExp(r'^[a-f0-9]{64}$').hasMatch(value);
bool _same(Map<String, Object?> raw, Map<String, Object?> expected) =>
    expected.entries.every(
      (entry) => raw.containsKey(entry.key) && raw[entry.key] == entry.value,
    );

class MobileNestedGitStashItem {
  const MobileNestedGitStashItem._(this.item, this.trackedOnly);
  final MobileGitStashItem item;
  final bool trackedOnly;
  String get oid => item.oid;
  String get message => item.message;
}

class MobileNestedGitStashCatalog {
  const MobileNestedGitStashCatalog._(
    this.scope,
    this.token,
    this.state,
    this.items,
  );
  final MobileNestedGitScope scope;
  final String token;
  final MobileGitStashState state;
  final List<MobileNestedGitStashItem> items;
  bool get canMutate => state.canMutate && !state.truncated;
  static Map<String, Object?> request(MobileNestedGitScope scope) => {
    'workspaceId': scope.workspaceId,
    'gitRoot': scope.gitRoot,
    'expectedBranch': scope.branch,
    'expectedHeadOid': scope.localBranches?.headOid,
  };
  Map<String, Object?> get anchor => {...request(scope), 'stashToken': token};

  factory MobileNestedGitStashCatalog.parse(
    Map<String, Object?> raw,
    MobileNestedGitScope scope,
  ) {
    if (scope.detachedHead ||
        scope.branch == null ||
        !_oid(scope.localBranches?.headOid) ||
        !_same(raw, request(scope)) ||
        !_token(raw['stashToken']) ||
        raw['branch'] != scope.branch ||
        raw['headOid'] != scope.localBranches?.headOid) {
      throw const FormatException('Nested stash scope differs.');
    }
    final state = MobileGitStashState.fromJson(raw);
    final rows = raw['items'] as List;
    final seen = <String>{};
    final items = <MobileNestedGitStashItem>[];
    for (var i = 0; i < rows.length; i++) {
      final row = rows[i];
      final item = state.items[i];
      if (row is! Map ||
          row['trackedOnly'] is! bool ||
          !_oid(item.oid) ||
          !seen.add(item.oid) ||
          item.message.length > 2048) {
        throw const FormatException('Invalid nested stash item.');
      }
      items.add(MobileNestedGitStashItem._(item, row['trackedOnly'] as bool));
    }
    return MobileNestedGitStashCatalog._(
      scope,
      raw['stashToken'] as String,
      state,
      List.unmodifiable(items),
    );
  }
  Map<String, Object?> previewRequest(MobileNestedGitStashItem item) {
    if (!items.contains(item) || !item.trackedOnly) {
      throw const FormatException('Invalid stash selection.');
    }
    return {...anchor, 'stashOid': item.oid};
  }

  MobileGitStashPreview parsePreview(
    Map<String, Object?> raw,
    MobileNestedGitStashItem item,
  ) {
    if (!_same(raw, previewRequest(item)) || raw['oid'] != item.oid) {
      throw const FormatException('Nested stash preview differs.');
    }
    return MobileGitStashPreview.fromJson(raw);
  }
}

enum MobileNestedGitStashAction { save, apply, pop, drop, discard }

bool canDiscardNestedGitChange(MobileWorkspaceGitStatusEntry entry) =>
    entry.unstaged &&
    !entry.untracked &&
    const {'modified', 'deleted', 'added'}.contains(entry.status);

class MobileNestedGitStashSelection {
  const MobileNestedGitStashSelection._(
    this.catalog,
    this.action,
    this.item,
    this.message,
    this.path,
  );
  final MobileNestedGitStashCatalog catalog;
  final MobileNestedGitStashAction action;
  final MobileNestedGitStashItem? item;
  final String? message;
  final String? path;

  static MobileNestedGitStashSelection? select(
    MobileNestedGitStashCatalog catalog,
    MobileNestedGitStashAction action, {
    MobileNestedGitStashItem? item,
    String? message,
    String? path,
  }) {
    if (!catalog.canMutate) return null;
    switch (action) {
      case MobileNestedGitStashAction.save:
        if (item != null ||
            path != null ||
            message == null ||
            !catalog.state.trackedChanges ||
            utf8.encode(message).length > 512 ||
            message.runes.any((r) => r < 32 || (r >= 127 && r <= 159))) {
          return null;
        }
      case MobileNestedGitStashAction.apply:
      case MobileNestedGitStashAction.pop:
      case MobileNestedGitStashAction.drop:
        if (message != null ||
            path != null ||
            item == null ||
            !item.trackedOnly ||
            !catalog.items.contains(item) ||
            (action != MobileNestedGitStashAction.drop &&
                catalog.state.trackedChanges)) {
          return null;
        }
      case MobileNestedGitStashAction.discard:
        if (item != null ||
            message != null ||
            path == null ||
            !validNestedGitPath(path) ||
            !catalog.scope.items.any(
              (entry) =>
                  entry.relativePath == path &&
                  canDiscardNestedGitChange(entry),
            )) {
          return null;
        }
    }
    return MobileNestedGitStashSelection._(
      catalog,
      action,
      item,
      message,
      path,
    );
  }

  Map<String, Object?> get request => {
    ...catalog.anchor,
    'action': action.name,
    'stashOid': item?.oid,
    'message': message,
    'relativePath': path,
  };
}

class MobileNestedGitStashReview {
  const MobileNestedGitStashReview._(this.selection, this.token, this.paths);
  final MobileNestedGitStashSelection selection;
  final String token;
  final List<String> paths;

  factory MobileNestedGitStashReview.parse(
    Map<String, Object?> raw,
    MobileNestedGitStashSelection selection,
  ) {
    final paths = raw['reviewPaths'];
    if (!_same(raw, selection.request) ||
        raw['applied'] != false ||
        raw['savedOid'] != null ||
        !_token(raw['reviewToken']) ||
        paths is! List ||
        paths.length > 200 ||
        paths.any((p) => p is! String || !validNestedGitPath(p)) ||
        paths.toSet().length != paths.length ||
        (selection.action == MobileNestedGitStashAction.discard &&
            (paths.length != 1 || paths.single != selection.path)) ||
        (selection.action == MobileNestedGitStashAction.save &&
            paths.isEmpty)) {
      throw const FormatException('Nested stash review differs.');
    }
    return MobileNestedGitStashReview._(
      selection,
      raw['reviewToken'] as String,
      List.unmodifiable(paths.cast<String>()),
    );
  }
  Map<String, Object?> get applyRequest => {
    ...selection.request,
    'expectedToken': token,
    'confirmed': true,
  };
  String? verifyReceipt(Map<String, Object?> raw) {
    final observed = raw['reviewPaths'];
    final saved = raw['savedOid'];
    if (!_same(raw, selection.request) ||
        raw['applied'] != true ||
        raw['reviewToken'] != token ||
        observed is! List ||
        observed.length != paths.length ||
        List.generate(
          paths.length,
          (i) => observed[i] == paths[i],
        ).any((same) => !same) ||
        (selection.action == MobileNestedGitStashAction.save
            ? !_oid(saved) ||
                  selection.catalog.items.any((item) => item.oid == saved)
            : saved != null)) {
      throw const FormatException('Nested stash result differs.');
    }
    return saved as String?;
  }
}
