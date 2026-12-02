import 'dart:io';

import 'package:alera/src/features/workbench/application/workspace_git_repository_change_count.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;

/// Relative roots use forward slashes; '' means the workspace root.
final workspaceGitRepositoriesProvider = FutureProvider.autoDispose
    .family<List<String>, String>((ref, workspacePath) {
      return const WorkspaceGitRepositoryScanner().scan(workspacePath);
    });

/// A manually focused root may be outside the bounded discovery scan. Keep it
/// selectable only if it is an independent repository, not a linked worktree.
final workspaceGitRepositorySelectableProvider = FutureProvider.autoDispose
    .family<bool, ({String workspacePath, String relativeRoot})>((ref, scope) {
      ref.watch(workspaceGitRepositoriesProvider(scope.workspacePath));
      return WorkspaceGitRepositoryScanner.isSelectableSubRepository(
        scope.workspacePath,
        scope.relativeRoot,
      );
    });

typedef _DirectoryToScan = ({
  Directory directory,
  String relativePath,
  int depth,
});

enum _GitRootKind { none, independent, linkedWorktree }

/// Detect independent repositories and submodules with direct .git markers.
/// Stay out of symlinks, worktree storage, and generated dependency directories.
final class WorkspaceGitRepositoryScanner {
  const WorkspaceGitRepositoryScanner({
    this.maxDepth = 8,
    this.maxDirectories = 2500,
    this.maxEntries = 20000,
    this.maxRepositories = 100,
  });

  final int maxDepth;
  final int maxDirectories;
  final int maxEntries;
  final int maxRepositories;

  static const Set<String> _excludedDirectories = <String>{
    '.git',
    '.worktrees',
    '.dart_tool',
    '.gradle',
    '.idea',
    '.next',
    '.nuxt',
    '.turbo',
    '.venv',
    '.yarn',
    'build',
    'dist',
    'node_modules',
    'target',
  };

  static Future<bool> isIndependentRepository(String path) async =>
      await _classifyRoot(path) == _GitRootKind.independent;

  /// Match the scanner's linked-worktree boundary even when a previously
  /// focused repository was not found during the bounded discovery scan.
  static Future<bool> isSelectableSubRepository(
    String workspacePath,
    String relativeRoot,
  ) async {
    final segments = relativeRoot.split('/');
    if (segments.any(
      (segment) =>
          segment.isEmpty ||
          segment == '.' ||
          segment == '..' ||
          segment.contains('\\') ||
          p.isAbsolute(segment),
    )) {
      return false;
    }
    final workspace = p.normalize(p.absolute(workspacePath));
    var path = workspace;
    try {
      for (var index = 0; index < segments.length; index++) {
        path = p.join(path, segments[index]);
        if (!p.isWithin(workspace, path) ||
            await FileSystemEntity.type(path, followLinks: false) !=
                FileSystemEntityType.directory) {
          return false;
        }
        final kind = await _classifyRoot(path);
        if (kind == _GitRootKind.linkedWorktree) return false;
        if (index == segments.length - 1) {
          return kind == _GitRootKind.independent;
        }
      }
    } on FileSystemException {
      return false;
    }
    return false;
  }

  static Future<_GitRootKind> _classifyRoot(String path) async {
    final marker = p.join(path, '.git');
    try {
      if (await Directory(marker).exists()) return _GitRootKind.independent;
      final file = File(marker);
      if (!await file.exists()) return _GitRootKind.none;
      final match = RegExp(
        r'^gitdir:\s*(.+)$',
        caseSensitive: false,
      ).firstMatch((await file.readAsString()).trim());
      final rawGitDir = match?.group(1)?.trim();
      if (rawGitDir == null || rawGitDir.isEmpty) return _GitRootKind.none;
      final gitDir = p.normalize(
        p.isAbsolute(rawGitDir) ? rawGitDir : p.join(path, rawGitDir),
      );
      // Git creates commondir in each linked worktree's private Git directory.
      // Submodules and --separate-git-dir repositories also use .git files,
      // but do not have that linked-worktree marker.
      if (await File(p.join(gitDir, 'commondir')).exists()) {
        return _GitRootKind.linkedWorktree;
      }
      return await Directory(gitDir).exists()
          ? _GitRootKind.independent
          : _GitRootKind.none;
    } on FileSystemException {
      return _GitRootKind.none;
    } on FormatException {
      return _GitRootKind.none;
    }
  }

  Future<List<String>> scan(String workspacePath) async {
    final root = Directory(workspacePath);
    if (!await root.exists()) return const <String>[];

    final pending = <_DirectoryToScan>[
      (directory: root, relativePath: '', depth: 0),
    ];
    final repositories = <String>[];
    var checkedDirectories = 0;
    var checkedEntries = 0;
    var nextDirectory = 0;

    while (nextDirectory < pending.length &&
        checkedDirectories < maxDirectories &&
        checkedEntries < maxEntries &&
        repositories.length < maxRepositories) {
      final current = pending[nextDirectory++];
      checkedDirectories++;
      final kind = await _classifyRoot(current.directory.path);
      if (kind == _GitRootKind.linkedWorktree &&
          current.relativePath.isNotEmpty) {
        // Do not discover repositories again inside another worktree checkout.
        continue;
      }
      if (kind != _GitRootKind.none) {
        // The explicitly opened workspace itself may be a linked worktree.
        repositories.add(current.relativePath);
      }

      if (current.depth >= maxDepth) continue;
      final children = <Directory>[];
      try {
        await for (final entry in current.directory.list(followLinks: false)) {
          checkedEntries++;
          if (checkedEntries >= maxEntries) break;
          if (entry is! Directory) continue;
          if (_excludedDirectories.contains(
            p.basename(entry.path).toLowerCase(),
          )) {
            continue;
          }
          children.add(entry);
        }
      } on FileSystemException {
        // One inaccessible directory must not hide sibling repositories.
      }
      children.sort(
        (a, b) => a.path.toLowerCase().compareTo(b.path.toLowerCase()),
      );
      for (final child in children) {
        final name = p.basename(child.path);
        pending.add((
          directory: child,
          relativePath: current.relativePath.isEmpty
              ? name
              : '${current.relativePath}/$name',
          depth: current.depth + 1,
        ));
      }
    }

    repositories.sort((a, b) {
      if (a.isEmpty) return -1;
      if (b.isEmpty) return 1;
      return a.toLowerCase().compareTo(b.toLowerCase());
    });
    return List<String>.unmodifiable(repositories);
  }
}

/// A lightweight, read-only, repository-scoped snapshot. Paths in two Git
/// repositories must never be combined into the same status or branch.
class const GitRepositoryOverviewSummary({
  required this.branch,
  required this.changedFiles,
  required this.ahead,
  required this.behind,
  required this.conflicts,
}) {
  final String? branch;
  final int changedFiles;
  final int ahead;
  final int behind;
  final bool conflicts;

  bool get available => branch != null;

  const new unavailable()
    : this(
        branch: null,
        changedFiles: 0,
        ahead: 0,
        behind: 0,
        conflicts: false,
      );
}

/// Loads at most [batchSize] repositories simultaneously, emitting partial
/// results to keep large multi-repo workspaces responsive. Individual failures
/// remain visible without failing the remaining repositories.
Stream<Map<String, GitRepositoryOverviewSummary>> loadGitRepositoryOverview({
  required String workspacePath,
  required Future<List<String>> roots,
  required Future<int> Function(String path) loadChangedFileCount,
  required Future<GitRepositoryState> Function(String path) loadRepositoryState,
  int batchSize = 3,
  bool Function()? isCancelled,
}) async* {
  if (batchSize < 1) throw ArgumentError.value(batchSize, 'batchSize');
  final discovered = await roots;
  final summaries = <String, GitRepositoryOverviewSummary>{};
  if (discovered.isEmpty) {
    yield const <String, GitRepositoryOverviewSummary>{};
  }
  for (var start = 0; start < discovered.length; start += batchSize) {
    if (isCancelled?.call() ?? false) return;
    final batch = discovered.skip(start).take(batchSize);
    final results = await Future.wait(
      batch.map((relativeRoot) async {
        final path = relativeRoot.isEmpty
            ? workspacePath
            : p.joinAll(<String>[workspacePath, ...relativeRoot.split('/')]);
        try {
          final values = await Future.wait<Object>(<Future<Object>>[
            loadChangedFileCount(path),
            loadRepositoryState(path),
          ]);
          final changedFiles = values[0] as int;
          final repo = values[1] as GitRepositoryState;
          return MapEntry(
            relativeRoot,
            GitRepositoryOverviewSummary(
              branch: repo.branch,
              changedFiles: changedFiles,
              ahead: repo.ahead,
              behind: repo.behind,
              conflicts: repo.hasConflicts,
            ),
          );
        } on Object {
          return MapEntry(
            relativeRoot,
            const GitRepositoryOverviewSummary.unavailable(),
          );
        }
      }),
    );
    if (isCancelled?.call() ?? false) return;
    for (final entry in results) {
      summaries[entry.key] = entry.value;
    }
    yield Map<String, GitRepositoryOverviewSummary>.unmodifiable(summaries);
  }
}

/// Lazy: the sidebar watches this provider only when the overview expands.
/// Closing the overview stops scheduling more Git reads after the current batch.
final workspaceGitRepositoryOverviewProvider = StreamProvider.autoDispose
    .family<Map<String, GitRepositoryOverviewSummary>, String>((
      ref,
      workspacePath,
    ) {
      var disposed = false;
      ref.onDispose(() => disposed = true);
      final roots = ref.watch(
        workspaceGitRepositoriesProvider(workspacePath).future,
      );
      final backend = ref.read(gitBackendProvider);
      return loadGitRepositoryOverview(
        workspacePath: workspacePath,
        roots: roots,
        loadChangedFileCount: (path) => loadWorkspaceGitRepositoryChangeCount(
          path: path,
          loadChangedPaths: backend.diffChangedPaths,
          loadStatus: backend.status,
        ),
        loadRepositoryState: backend.repositoryState,
        isCancelled: () => disposed,
      );
    });
