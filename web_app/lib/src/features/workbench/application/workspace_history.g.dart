// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_history.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Commits of the current branch, or of all branches, newest first.

@ProviderFor(WorkspaceHistory)
final workspaceHistoryProvider = WorkspaceHistoryFamily._();

/// Commits of the current branch, or of all branches, newest first.
final class WorkspaceHistoryProvider
    extends
        $AsyncNotifierProvider<WorkspaceHistory, MobileWorkspaceGitHistory> {
  /// Commits of the current branch, or of all branches, newest first.
  WorkspaceHistoryProvider._({
    required WorkspaceHistoryFamily super.from,
    required (String, String, {bool allBranches}) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceHistoryProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceHistoryHash();

  @override
  String toString() {
    return r'workspaceHistoryProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  WorkspaceHistory create() => WorkspaceHistory();

  @override
  bool operator ==(Object other) {
    return other is WorkspaceHistoryProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceHistoryHash() => r'eda04a6202f38e629b252d17aeb81c4565d83752';

/// Commits of the current branch, or of all branches, newest first.

final class WorkspaceHistoryFamily extends $Family
    with
        $ClassFamilyOverride<
          WorkspaceHistory,
          AsyncValue<MobileWorkspaceGitHistory>,
          MobileWorkspaceGitHistory,
          FutureOr<MobileWorkspaceGitHistory>,
          (String, String, {bool allBranches})
        > {
  WorkspaceHistoryFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceHistoryProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Commits of the current branch, or of all branches, newest first.

  WorkspaceHistoryProvider call(
    String runtimeId,
    String workspaceId, {
    required bool allBranches,
  }) => WorkspaceHistoryProvider._(
    argument: (runtimeId, workspaceId, allBranches: allBranches),
    from: this,
  );

  @override
  String toString() => r'workspaceHistoryProvider';
}

/// Commits of the current branch, or of all branches, newest first.

abstract class _$WorkspaceHistory
    extends $AsyncNotifier<MobileWorkspaceGitHistory> {
  late final _$args = ref.$arg as (String, String, {bool allBranches});
  String get runtimeId => _$args.$1;
  String get workspaceId => _$args.$2;
  bool get allBranches => _$args.allBranches;

  FutureOr<MobileWorkspaceGitHistory> build(
    String runtimeId,
    String workspaceId, {
    required bool allBranches,
  });
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              AsyncValue<MobileWorkspaceGitHistory>,
              MobileWorkspaceGitHistory
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<MobileWorkspaceGitHistory>,
                MobileWorkspaceGitHistory
              >,
              AsyncValue<MobileWorkspaceGitHistory>,
              Object?,
              Object?
            >;
    return element.handleCreate(
      ref,
      () => build(_$args.$1, _$args.$2, allBranches: _$args.allBranches),
    );
  }
}

/// Files changed by [commit], compared with its first parent.

@ProviderFor(commitFiles)
final commitFilesProvider = CommitFilesFamily._();

/// Files changed by [commit], compared with its first parent.

final class CommitFilesProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileWorkspaceGitComparison>,
          MobileWorkspaceGitComparison,
          FutureOr<MobileWorkspaceGitComparison>
        >
    with
        $FutureModifier<MobileWorkspaceGitComparison>,
        $FutureProvider<MobileWorkspaceGitComparison> {
  /// Files changed by [commit], compared with its first parent.
  CommitFilesProvider._({
    required CommitFilesFamily super.from,
    required (String, String, {String commit, String? baseCommit})
    super.argument,
  }) : super(
         retry: neverRetry,
         name: r'commitFilesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$commitFilesHash();

  @override
  String toString() {
    return r'commitFilesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileWorkspaceGitComparison> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileWorkspaceGitComparison> create(Ref ref) {
    final argument =
        this.argument as (String, String, {String commit, String? baseCommit});
    return commitFiles(
      ref,
      argument.$1,
      argument.$2,
      commit: argument.commit,
      baseCommit: argument.baseCommit,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is CommitFilesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$commitFilesHash() => r'f0cc47811877d32d77e278cd1ba3d75675888ad9';

/// Files changed by [commit], compared with its first parent.

final class CommitFilesFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileWorkspaceGitComparison>,
          (String, String, {String commit, String? baseCommit})
        > {
  CommitFilesFamily._()
    : super(
        retry: neverRetry,
        name: r'commitFilesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Files changed by [commit], compared with its first parent.

  CommitFilesProvider call(
    String runtimeId,
    String workspaceId, {
    required String commit,
    required String? baseCommit,
  }) => CommitFilesProvider._(
    argument: (runtimeId, workspaceId, commit: commit, baseCommit: baseCommit),
    from: this,
  );

  @override
  String toString() => r'commitFilesProvider';
}
