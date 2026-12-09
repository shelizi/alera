import 'dart:io';
import 'dart:convert';

import 'package:crypto/crypto.dart';
import 'package:path/path.dart' as p;
import 'package:alera/src/shared/infra/git/git_backend.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';

import '../domain/workspace.dart';
import '../domain/workspace_source_control_scope.dart';
import '../domain/workspace_tab_record.dart';
import '../domain/workbench_view_prefs.dart';
import 'mcp_git_diff_snapshot.dart';
import 'mcp_editor_snapshot.dart';
import 'mcp_git_history_snapshot.dart';
import 'workbench_branch_favorites.dart';

/// Only persisted selection data participates in a headless query. A changed
/// Tab identity or filter must not receive an older asynchronous result.
Object mcpGitTabIdentity(WorkspaceTabRecord tab) => (
  tab.id,
  tab.workspaceId,
  tab.createdAt,
  tab.kind,
  tab.filePath,
  tab.gitDiffRoot,
  tab.gitDiffScope,
  tab.gitDiffSource,
  tab.gitDiffArea,
  tab.gitDiffCommitOid,
  tab.gitDiffParentOid,
  tab.gitDiffOldPath,
  tab.gitHistoryFilePath,
  tab.gitHistoryAllBranches,
  tab.gitHistorySelectedRef,
  tab.gitHistoryFavoritesOnly,
  tab.gitHistoryMergedBranchVisibility,
  tab.gitHistoryMergedIntoRef,
);

String? _relative(String? value) {
  if (value == null ||
      p.windows.isAbsolute(value) ||
      RegExp(r'^[a-zA-Z]:').hasMatch(value) ||
      value.contains('\u0000'))
    return null;
  return normalizeWorkspaceRelativePath(value);
}

bool _oid(String? value) =>
    value != null &&
    RegExp(r'^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$').hasMatch(value);

/// Fresh bounded read-only Git projection for the exact persisted Tab, never
/// a reconstruction of the previously displayed graph/patch. No checkout,
/// fetch, index mutation, editor creation or branch comparison cache changes.
Future<T?> _withGitScope<T>({
  required Workspace workspace,
  required WorkspaceTabRecord tab,
  required GitBackend backend,
  required WorkbenchViewPrefs prefs,
  required bool Function() isCurrent,
  required Future<T?> Function(WorkspaceSourceControlScope scope) inspect,
}) async {
  if (!isCurrent() ||
      !workspace.isActive ||
      workspace.isArchived ||
      workspace.id != tab.workspaceId ||
      (tab.kind != WorkspaceTabKind.gitHistory &&
          tab.kind != WorkspaceTabKind.gitDiff))
    return null;
  final relativeRoot = _relative(tab.gitDiffRoot);
  if (tab.gitDiffRoot != null && relativeRoot == null) return null;
  try {
    final canonicalWorkspace = await Directory(workspace.path)
        .resolveSymbolicLinks();
    final requestedRoot = relativeRoot == null
        ? canonicalWorkspace
        : p.joinAll([canonicalWorkspace, ...relativeRoot.split('/')]);
    final path = await Directory(requestedRoot).resolveSymbolicLinks();
    if (!isCurrent() ||
        (!p.equals(path, canonicalWorkspace) &&
            !p.isWithin(canonicalWorkspace, path)))
      return null;
    Future<bool> validRoot() async {
      if (!isCurrent()) return false;
      final current = await Directory(requestedRoot).resolveSymbolicLinks();
      if (!p.equals(current, path) || !isCurrent()) return false;
      final root = await backend.repositoryRoot(path);
      return root != null &&
          isCurrent() &&
          p.equals(await Directory(root).resolveSymbolicLinks(), path) &&
          isCurrent();
    }

    if (!await validRoot()) return null;
    final scope = WorkspaceSourceControlScope(
      workspaceId: workspace.id,
      workspacePath: workspace.path,
      path: path,
      relativeRoot: relativeRoot,
    );
    final result = await inspect(scope);
    if (result == null || !await validRoot()) return null;
    return result;
  } catch (_) {
    return null;
  }
}

Future<String?> readUnmountedGitSnapshot({
  required Workspace workspace,
  required WorkspaceTabRecord tab,
  required GitBackend backend,
  required WorkbenchViewPrefs prefs,
  required bool Function() isCurrent,
}) => _withGitScope<String>(
  workspace: workspace,
  tab: tab,
  backend: backend,
  prefs: prefs,
  isCurrent: isCurrent,
  inspect: (scope) async {
    final text = tab.kind == WorkspaceTabKind.gitHistory
        ? await _history(backend, tab, workspace, prefs, scope, isCurrent)
        : await _diff(backend, tab, prefs, scope, isCurrent);
    return text != null && text.length <= 2 * 1024 * 1024 ? text : null;
  },
);

typedef _HistoryPage = ({
  List<GitHistoryItem> items,
  bool hasMore,
  GitHistoryResult? result,
});

String _gitDigest(Object? value) =>
    sha256.convert(utf8.encode(jsonEncode(value))).toString().substring(0, 32);

String _commitFingerprint(GitHistoryItem item) => _gitDigest([
  item.id,
  item.parentIds,
  item.subject,
  item.message,
  item.author,
  item.timestamp?.microsecondsSinceEpoch,
  for (final ref in item.references) [ref.id, ref.name, ref.revision],
]);

/// A bounded, live history walk. Revalidate its leading page and the previous
/// boundary row on every continuation. This is not a frozen repository-wide
/// transaction: remote ref/tag changes outside those rows may still require
/// restarting a search. Only whole commit records count as inspected.
Future<Map<String, Object?>?> searchUnmountedGitHistoryBatch({
  required Workspace workspace,
  required WorkspaceTabRecord tab,
  required GitBackend backend,
  required WorkbenchViewPrefs prefs,
  required bool Function() isCurrent,
  required String windowId,
  required String query,
  required String cursor,
}) async {
  if (tab.kind != WorkspaceTabKind.gitHistory ||
      query.trim().isEmpty ||
      query.length > 512)
    return null;
  const batchSize = 32;
  const maxCommits = 16384;
  final parsed = cursor == 'start'
      ? null
      : RegExp(r'^([0-9a-f]{32}):([1-9][0-9]{0,4}):([0-9a-f]{32})$')
            .firstMatch(cursor);
  if (cursor != 'start' && parsed == null) return null;
  final start = parsed == null ? 1 : int.parse(parsed.group(2)!);
  if (start > maxCommits || (parsed != null && start < 2)) return null;
  return _withGitScope<Map<String, Object?>>(
    workspace: workspace,
    tab: tab,
    backend: backend,
    prefs: prefs,
    isCurrent: isCurrent,
    inspect: (scope) async {
      Future<_HistoryPage?> head() => _historyPage(
        backend,
        tab,
        workspace,
        prefs,
        scope,
        isCurrent,
        limit: batchSize,
      );
      String signature(_HistoryPage page) => _gitDigest([
        windowId,
        workspace.id,
        workspace.projectId,
        scope.path,
        mcpGitTabIdentity(tab).toString(),
        query,
        (prefs
                  .favoriteBranchesByRepository[branchFavoritesScopeKey(
                    workspace.projectId,
                    scope.relativeRoot,
                  )]
                  ?.toList() ??
              <String>[])
          ..sort(),
        page.result?.currentRef?.revision,
        page.result?.remoteRef?.revision,
        page.result?.baseRef?.revision,
        page.hasMore,
        for (final item in page.items) _commitFingerprint(item),
      ]);
      final leading = await head();
      if (leading == null || !isCurrent()) return null;
      final revision = signature(leading);
      if (parsed != null && parsed.group(1) != revision) return null;
      final page = start == 1
          ? leading
          : await _historyPage(
              backend,
              tab,
              workspace,
              prefs,
              scope,
              isCurrent,
              limit: batchSize + 1,
              offset: start - 2,
            );
      if (page == null || !isCurrent()) return null;
      if (start > 1 &&
          (page.items.length < 2 ||
              _commitFingerprint(page.items.first) != parsed!.group(3)))
        return null;
      final items = start == 1
          ? page.items
          : page.items.skip(1).toList(growable: false);
      if (items.length > batchSize ||
          (items.isEmpty && page.hasMore) ||
          start + items.length - 1 > maxCommits)
        return null;
      final seen = <String>{};
      var scanned = 0;
      Map<String, Object?>? hit;
      for (final item in items) {
        if (!isCurrent() || !seen.add(item.id)) return null;
        // Never certify a miss for an omitted oversized commit message.
        final text = projectMcpGitHistory(
          [item],
          hasMore: false,
          pageFailed: false,
        );
        if (text.contains(
          '[Snapshot size limit reached; later loaded commits omitted]',
        ))
          return null;
        final body = text.substring(text.indexOf('\n') + 1);
        final result = inspectMcpEditorText(
          text: body,
          dirty: false,
          action: 'search_editor_tab',
          arguments: {'query': query},
        );
        if (result == null) return null;
        scanned++;
        if (result['found'] == true) {
          hit = result;
          break;
        }
      }
      // Verify the leading page after native work; reject shifts rather than
      // silently counting a different live history as the previous snapshot.
      final fresh = await head();
      if (fresh == null || !isCurrent() || signature(fresh) != revision)
        return null;
      final next = start + scanned;
      if (hit == null && page.hasMore && (scanned == 0 || next > maxCommits))
        return null;
      return <String, Object?>{
        'found': hit != null,
        'dirty': false,
        'revision': revision,
        'startUnit': start,
        'scannedUnits': scanned,
        'nextGitCursor': hit == null && page.hasMore
            ? '$revision:$next:${_commitFingerprint(items.last)}'
            : null,
        if (hit != null) ...{
          'unitNumber': next - 1,
          'commitId': items[scanned - 1].id,
          'snippet': hit['snippet'],
          'line': hit['line'],
          'column': hit['column'],
        },
      };
    },
  );
}

Future<String?> _history(
  GitBackend backend,
  WorkspaceTabRecord tab,
  Workspace workspace,
  WorkbenchViewPrefs prefs,
  WorkspaceSourceControlScope scope,
  bool Function() live,
) async {
  final page = await _historyPage(backend, tab, workspace, prefs, scope, live);
  if (page == null) return null;
  if (page.result == null)
    return '[Queried Git History; no favorite branches]\n';
  return projectMcpGitHistory(
    page.items,
    hasMore: page.hasMore,
    pageFailed: false,
  ).replaceFirst(
    '[Loaded Git History rows; not a repository-wide search]',
    '[Queried Git History; first 200 matching commits; not a displayed snapshot]',
  );
}

Future<_HistoryPage?> _historyPage(
  GitBackend backend,
  WorkspaceTabRecord tab,
  Workspace workspace,
  WorkbenchViewPrefs prefs,
  WorkspaceSourceControlScope scope,
  bool Function() live, {
  int limit = 200,
  int? offset,
}) async {
  final filePath = _relative(tab.gitHistoryFilePath);
  if (tab.gitHistoryFilePath != null && filePath == null) return null;
  List<String>? includedRefs;
  if (tab.gitHistoryFavoritesOnly) {
    final favorites =
        prefs.favoriteBranchesByRepository[branchFavoritesScopeKey(
          workspace.projectId,
          scope.relativeRoot,
        )] ??
        const <String>{};
    final branches = await backend.listBranches(scope.path);
    if (!live()) return null;
    includedRefs = favoriteBranchesFirst(
      branches.where(favorites.contains),
      favorites,
    );
    if (includedRefs.isEmpty)
      return (items: <GitHistoryItem>[], hasMore: false, result: null);
    if (includedRefs.length > 64) return null;
  } else if (filePath != null && !tab.gitHistoryAllBranches) {
    includedRefs = [
      tab.gitHistorySelectedRef ?? await backend.currentBranch(scope.path),
    ];
  }
  if (!live()) return null;
  final result = await backend.history(
    scope.path,
    limit: limit,
    offset: offset,
    baseRef: tab.gitHistoryAllBranches ? null : tab.gitHistorySelectedRef,
    includeAllRefs: tab.gitHistoryAllBranches,
    includedRefs: includedRefs,
    filePath: filePath,
  );
  if (!live() || result.items.length > limit) return null;
  var items = result.items;
  // Merged-name filtering affects branch labels; graph lane collapsing is
  // presentation-only. Preserve true commit ancestry in the queried snapshot.
  if (tab.gitHistoryAllBranches &&
      tab.gitHistoryMergedBranchVisibility !=
          WorkspaceGitHistoryMergedBranchVisibility.showAll) {
    final target =
        tab.gitHistoryMergedIntoRef ?? await backend.currentBranch(scope.path);
    if (!live()) return null;
    bool branch(GitHistoryItemRef ref) =>
        ref.category == GitHistoryRefCategory.branches ||
        ref.category == GitHistoryRefCategory.remoteBranches ||
        ref.id.startsWith('refs/heads/') ||
        ref.id.startsWith('refs/remotes/');
    final refs = {
      for (final item in items)
        for (final ref in item.references)
          if (branch(ref) && ref.name != target) ref.name,
    };
    if (refs.length > 32) return null;
    final hidden = <String>{};
    for (final name in refs) {
      if (!live()) return null;
      if (await backend.isAncestor(
        path: scope.path,
        ancestorRef: name,
        descendantRef: target,
      ))
        hidden.add(name);
    }
    if (!live()) return null;
    items = items
        .map(
          (item) => item.copyWith(
            references: item.references
                .where((ref) => !branch(ref) || !hidden.contains(ref.name))
                .toList(),
          ),
        )
        .toList();
  }
  return (items: items, hasMore: result.hasMore, result: result);
}

Future<String?> _diff(
  GitBackend backend,
  WorkspaceTabRecord tab,
  WorkbenchViewPrefs prefs,
  WorkspaceSourceControlScope scope,
  bool Function() live,
) async {
  final file = _relative(tab.filePath);
  final old = _relative(tab.gitDiffOldPath);
  final sourceFile = scope.toSourceRelativePath(file);
  final sourceOld = scope.toSourceRelativePath(old);
  if ((tab.filePath != null && (sourceFile == null || sourceFile.isEmpty)) ||
      (tab.gitDiffOldPath != null && (sourceOld == null || sourceOld.isEmpty)))
    return null;
  final whitespace = GitDiffWhitespaceMode.values.firstWhere(
    (mode) => mode.name == prefs.gitDiffWhitespaceMode,
    orElse: () => GitDiffWhitespaceMode.normal,
  );
  final head = tab.gitDiffCommitOid;
  final parent = tab.gitDiffParentOid;
  final GitDiffResult result;
  switch (tab.gitDiffSource) {
    case WorkspaceGitDiffSource.fileRevision:
      if (!_oid(head) || sourceFile == null) return null;
      result = await backend.fileRevisionDiff(
        path: scope.path,
        filePath: sourceFile,
        revisionOid: head!,
        whitespaceMode: whitespace,
      );
    case WorkspaceGitDiffSource.commit:
    case WorkspaceGitDiffSource.pullRequest:
      if (!_oid(head) || (parent != null && !_oid(parent))) return null;
      result = await backend.commitDiff(
        path: scope.path,
        commitOid: head!,
        parentOid: parent,
        filePath: sourceFile,
        oldPath: sourceOld,
        whitespaceMode: whitespace,
      );
    case WorkspaceGitDiffSource.branchCompare:
      if (!_oid(head) || !_oid(parent)) return null;
      final comparison = await backend.compareRange(
        path: scope.path,
        baseRef: parent!,
        headRef: head!,
      );
      if (!live() ||
          comparison.summary.status != GitCommitCompareStatus.ready ||
          comparison.summary.commitOid != head ||
          comparison.summary.parentOid != parent)
        return null;
      final resident = <(String?, String?), GitDiffResult>{};
      for (final entry in comparison.entries.take(4)) {
        if (!live() ||
            _relative(entry.path) == null ||
            (entry.oldPath != null && _relative(entry.oldPath) == null))
          return null;
        resident[(entry.path, entry.oldPath)] = await backend.commitDiff(
          path: scope.path,
          commitOid: head,
          parentOid: parent,
          filePath: entry.path,
          oldPath: entry.oldPath,
          whitespaceMode: whitespace,
        );
      }
      if (!live()) return null;
      return projectMcpBranchDiff(
        comparison: comparison,
        resident: resident,
        selectedKey: (sourceFile, sourceOld),
      )?.replaceFirst(
        '[Pinned comparison: file names and loaded patch previews only]',
        '[Queried pinned comparison: file inventory and first four patch previews]',
      );
    case WorkspaceGitDiffSource.workingTree:
      switch (tab.gitDiffScope) {
        case WorkspaceGitDiffScope.file:
          if (sourceFile == null || tab.gitDiffArea == null) return null;
          result = await backend.diff(
            path: scope.path,
            filePath: sourceFile,
            area: tab.gitDiffArea!,
            whitespaceMode: whitespace,
          );
        case WorkspaceGitDiffScope.fileAll:
          if (sourceFile == null) return null;
          result = await backend.diffAll(
            path: scope.path,
            filePath: sourceFile,
            whitespaceMode: whitespace,
          );
        case WorkspaceGitDiffScope.all:
          final paths = await backend.diffChangedPaths(scope.path);
          if (!live() || paths == null) return null;
          if (paths.isEmpty) return '[Queried Git Diff; no current changes]\n';
          final page = await backend.diffAllPage(
            path: scope.path,
            filePaths: paths.take(16).toList(growable: false),
            whitespaceMode: whitespace,
          );
          result = GitDiffResult(
            files: page.files,
            truncated: page.truncated || paths.length > 16,
          );
        case null:
          return null;
      }
  }
  if (!live()) return null;
  final projected = projectMcpGitDiff(result);
  return projected == null
      ? null
      : '[Queried Git Diff; current bounded patch, not a displayed snapshot]\n$projected';
}

typedef _DiffPlanEntry = ({String path, String? oldPath, String? status});

/// File-wise search of an exact unmounted comparison. Fixed SHA comparisons
/// verify their complete inventory. Live changes verify the leading patch,
/// previous boundary and current batch, but do not freeze older files.
Future<Map<String, Object?>?> searchUnmountedGitDiffBatch({
  required Workspace workspace,
  required WorkspaceTabRecord tab,
  required GitBackend backend,
  required WorkbenchViewPrefs prefs,
  required bool Function() isCurrent,
  required String windowId,
  required String query,
  required String cursor,
}) async {
  if (tab.kind != WorkspaceTabKind.gitDiff ||
      query.trim().isEmpty ||
      query.length > 512)
    return null;
  const batchSize = 8;
  const maxFiles = 16384;
  final parsed = cursor == 'start'
      ? null
      : RegExp(
          r'^([0-9a-f]{32}):([1-9][0-9]{0,4}):([0-9a-f]{32}):(0|[1-9][0-9]{0,4})$',
        ).firstMatch(cursor);
  if (cursor != 'start' && parsed == null) return null;
  final start = parsed == null ? 1 : int.parse(parsed.group(2)!);
  final priorIncomplete = parsed == null ? 0 : int.parse(parsed.group(4)!);
  if (start > maxFiles ||
      (parsed != null && start < 2) ||
      priorIncomplete >= start)
    return null;
  return _withGitScope<Map<String, Object?>>(
    workspace: workspace,
    tab: tab,
    backend: backend,
    prefs: prefs,
    isCurrent: isCurrent,
    inspect: (scope) async {
      final file = scope.toSourceRelativePath(_relative(tab.filePath));
      final old = scope.toSourceRelativePath(_relative(tab.gitDiffOldPath));
      if ((tab.filePath != null && (file == null || file.isEmpty)) ||
          (tab.gitDiffOldPath != null && (old == null || old.isEmpty)))
        return null;
      final head = tab.gitDiffCommitOid;
      final parent = tab.gitDiffParentOid;
      final source = tab.gitDiffSource;
      final live =
          source == WorkspaceGitDiffSource.workingTree ||
          source == WorkspaceGitDiffSource.fileRevision;
      final whitespace = GitDiffWhitespaceMode.values.firstWhere(
        (mode) => mode.name == prefs.gitDiffWhitespaceMode,
        orElse: () => GitDiffWhitespaceMode.normal,
      );
      bool validPath(String? path) =>
          path != null && path.length <= 1024 && _relative(path) == path;
      Future<List<_DiffPlanEntry>?> plan() async {
        if (!isCurrent()) return null;
        if (source == WorkspaceGitDiffSource.workingTree) {
          switch (tab.gitDiffScope) {
            case WorkspaceGitDiffScope.file:
              if (file == null || tab.gitDiffArea == null) return null;
              return [(path: file, oldPath: old, status: tab.gitDiffArea!.key)];
            case WorkspaceGitDiffScope.fileAll:
              if (file == null) return null;
              return [(path: file, oldPath: old, status: null)];
            case WorkspaceGitDiffScope.all:
              final paths = await backend.diffChangedPaths(scope.path);
              if (paths == null || !isCurrent()) return null;
              return [
                for (final path in paths)
                  (path: path, oldPath: null, status: null),
              ];
            case null:
              return null;
          }
        }
        if (!_oid(head) || (parent != null && !_oid(parent))) return null;
        if (source == WorkspaceGitDiffSource.fileRevision) {
          if (file == null) return null;
          return [(path: file, oldPath: old, status: null)];
        }
        if (source != WorkspaceGitDiffSource.branchCompare && file != null) {
          return [(path: file, oldPath: old, status: null)];
        }
        if (source == WorkspaceGitDiffSource.branchCompare && parent == null)
          return null;
        final comparison = parent == null
            ? await backend.commitCompare(path: scope.path, commitId: head!)
            : await backend.compareRange(
                path: scope.path,
                baseRef: parent,
                headRef: head!,
              );
        if (!isCurrent() ||
            comparison.summary.status != GitCommitCompareStatus.ready ||
            comparison.summary.commitOid != head ||
            comparison.summary.parentOid != parent ||
            comparison.summary.changedFiles != comparison.entries.length)
          return null;
        return [
          for (final entry in comparison.entries)
            (
              path: entry.path,
              oldPath: entry.oldPath,
              status: entry.status.badge,
            ),
        ];
      }

      final entries = await plan();
      if (entries == null || entries.length > maxFiles || !isCurrent())
        return null;
      List<_DiffPlanEntry>? canonical(List<_DiffPlanEntry> values) {
        if (values.length > maxFiles) return null;
        final keys = <(String, String?)>{};
        var chars = 0;
        for (final entry in values) {
          if (!validPath(entry.path) ||
              (entry.oldPath != null && !validPath(entry.oldPath)) ||
              !keys.add((entry.path, entry.oldPath)))
            return null;
          chars += entry.path.length + (entry.oldPath?.length ?? 0);
          if (chars > 2 * 1024 * 1024) return null;
        }
        return values.toList()..sort((a, b) {
          final order = a.path.compareTo(b.path);
          return order == 0
              ? (a.oldPath ?? '').compareTo(b.oldPath ?? '')
              : order;
        });
      }

      final ordered = canonical(entries);
      if (ordered == null ||
          start > ordered.length + 1 ||
          (parsed != null && start > ordered.length))
        return null;
      String inventory(List<_DiffPlanEntry> values) => _gitDigest([
        for (final entry in values) [entry.path, entry.oldPath, entry.status],
      ]);
      final inventoryDigest = inventory(ordered);
      Future<({String text, bool incomplete, String fingerprint})?> load(
        _DiffPlanEntry entry,
      ) async {
        if (!isCurrent()) return null;
        final GitDiffResult result;
        switch (source) {
          case WorkspaceGitDiffSource.workingTree:
            result = tab.gitDiffScope == WorkspaceGitDiffScope.file
                ? await backend.diff(
                    path: scope.path,
                    filePath: entry.path,
                    area: tab.gitDiffArea!,
                    whitespaceMode: whitespace,
                  )
                : await backend.diffAll(
                    path: scope.path,
                    filePath: entry.path,
                    whitespaceMode: whitespace,
                  );
          case WorkspaceGitDiffSource.fileRevision:
            result = await backend.fileRevisionDiff(
              path: scope.path,
              filePath: entry.path,
              revisionOid: head!,
              whitespaceMode: whitespace,
            );
          case WorkspaceGitDiffSource.commit:
          case WorkspaceGitDiffSource.pullRequest:
          case WorkspaceGitDiffSource.branchCompare:
            result = await backend.commitDiff(
              path: scope.path,
              commitOid: head!,
              parentOid: parent,
              filePath: entry.path,
              oldPath: entry.oldPath,
              whitespaceMode: whitespace,
            );
        }
        if (!isCurrent()) return null;
        if (result.files.any(
          (f) =>
              f.path != entry.path &&
              f.oldPath != entry.path &&
              (entry.oldPath == null ||
                  (f.path != entry.oldPath && f.oldPath != entry.oldPath)),
        ))
          return null;
        final knownChange =
            entry.status != null ||
            (source == WorkspaceGitDiffSource.workingTree &&
                tab.gitDiffScope == WorkspaceGitDiffScope.all);
        final incomplete =
            result.truncated ||
            (knownChange &&
                result.files.isEmpty &&
                whitespace == GitDiffWhitespaceMode.normal) ||
            result.files.any(
              (f) =>
                  f.isLarge ||
                  f.isBinary ||
                  f.isGitlink ||
                  f.truncated ||
                  f.linePreviewTruncated,
            );
        final projected = projectMcpGitDiff(result);
        final text =
            'File: ${entry.path}\n${entry.oldPath == null ? '' : 'Old path: ${entry.oldPath}\n'}'
            '${result.files.isEmpty ? '' : projected ?? ''}';
        if (text.length > 2 * 1024 * 1024) return null;
        return (
          text: text,
          incomplete: incomplete || projected == null,
          fingerprint: _gitDigest([
            entry.path,
            entry.oldPath,
            text,
            incomplete || projected == null,
          ]),
        );
      }

      final first = live && ordered.isNotEmpty
          ? await load(ordered.first)
          : null;
      if (live && ordered.isNotEmpty && first == null) return null;
      final revision = _gitDigest([
        windowId,
        workspace.projectId,
        workspace.id,
        scope.path,
        mcpGitTabIdentity(tab).toString(),
        query,
        whitespace.name,
        inventoryDigest,
        first?.fingerprint,
      ]);
      if (parsed != null && parsed.group(1) != revision) return null;
      if (parsed != null) {
        final previous = ordered[start - 2];
        final anchor = live
            ? (await load(previous))?.fingerprint
            : _gitDigest([previous.path, previous.oldPath, previous.status]);
        if (anchor == null ||
            _gitDigest([anchor, priorIncomplete]) != parsed.group(3))
          return null;
      }
      var scanned = 0;
      var incomplete = priorIncomplete;
      String? anchor;
      Map<String, Object?>? hit;
      String? hitPath;
      final visited = <(_DiffPlanEntry, String)>[];
      for (
        var index = start - 1;
        index < ordered.length && scanned < batchSize;
        index++
      ) {
        final entry = ordered[index];
        final patch = index == 0 && first != null ? first : await load(entry);
        if (patch == null || !isCurrent()) return null;
        final match = inspectMcpEditorText(
          text: patch.text,
          dirty: false,
          action: 'search_editor_tab',
          arguments: {'query': query},
        );
        if (match == null) return null;
        scanned++;
        if (patch.incomplete) incomplete++;
        anchor = live
            ? patch.fingerprint
            : _gitDigest([entry.path, entry.oldPath, entry.status]);
        if (live) visited.add((entry, patch.fingerprint));
        if (match['found'] == true) {
          hit = match;
          hitPath = entry.path;
          break;
        }
      }
      if (live) {
        final check = await plan();
        final fresh = check == null ? null : canonical(check);
        if (fresh == null || inventory(fresh) != inventoryDigest) return null;
        if (first != null &&
            (await load(ordered.first))?.fingerprint != first.fingerprint)
          return null;
        if (parsed != null) {
          final boundary = await load(ordered[start - 2]);
          if (boundary == null ||
              _gitDigest([boundary.fingerprint, priorIncomplete]) !=
                  parsed.group(3))
            return null;
        }
        for (final (entry, fingerprint) in visited) {
          if ((await load(entry))?.fingerprint != fingerprint) return null;
        }
      }
      if (!isCurrent()) return null;
      final next = start + scanned;
      return <String, Object?>{
        'found': hit != null,
        'dirty': false,
        'revision': revision,
        'startUnit': start,
        'scannedUnits': scanned,
        'unitCount': ordered.length,
        'incompleteUnits': incomplete,
        'nextGitDiffCursor':
            hit == null && next <= ordered.length && anchor != null
            ? '$revision:$next:${_gitDigest([anchor, incomplete])}:$incomplete'
            : null,
        if (hit != null) ...{
          'unitNumber': next - 1,
          'filePath': hitPath,
          'snippet': hit['snippet'],
          'line': hit['line'],
          'column': hit['column'],
        },
      };
    },
  );
}
