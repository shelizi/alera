// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_history.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The commits of a [view], newest first.

@ProviderFor(WorkspaceHistory)
final workspaceHistoryProvider = WorkspaceHistoryFamily._();

/// The commits of a [view], newest first.
final class WorkspaceHistoryProvider
    extends
        $AsyncNotifierProvider<WorkspaceHistory, MobileWorkspaceGitHistory> {
  /// The commits of a [view], newest first.
  WorkspaceHistoryProvider._({
    required WorkspaceHistoryFamily super.from,
    required (String, String, {HistoryView view}) super.argument,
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

String _$workspaceHistoryHash() => r'679e56a821f205fcae1d5094a94e489262f45664';

/// The commits of a [view], newest first.

final class WorkspaceHistoryFamily extends $Family
    with
        $ClassFamilyOverride<
          WorkspaceHistory,
          AsyncValue<MobileWorkspaceGitHistory>,
          MobileWorkspaceGitHistory,
          FutureOr<MobileWorkspaceGitHistory>,
          (String, String, {HistoryView view})
        > {
  WorkspaceHistoryFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceHistoryProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The commits of a [view], newest first.

  WorkspaceHistoryProvider call(
    String runtimeId,
    String workspaceId, {
    required HistoryView view,
  }) => WorkspaceHistoryProvider._(
    argument: (runtimeId, workspaceId, view: view),
    from: this,
  );

  @override
  String toString() => r'workspaceHistoryProvider';
}

/// The commits of a [view], newest first.

abstract class _$WorkspaceHistory
    extends $AsyncNotifier<MobileWorkspaceGitHistory> {
  late final _$args = ref.$arg as (String, String, {HistoryView view});
  String get runtimeId => _$args.$1;
  String get workspaceId => _$args.$2;
  HistoryView get view => _$args.view;

  FutureOr<MobileWorkspaceGitHistory> build(
    String runtimeId,
    String workspaceId, {
    required HistoryView view,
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
      () => build(_$args.$1, _$args.$2, view: _$args.view),
    );
  }
}

/// Which commits lead to the newest one of a branch, as far back as the Host
/// lists them.

@ProviderFor(branchParents)
final branchParentsProvider = BranchParentsFamily._();

/// Which commits lead to the newest one of a branch, as far back as the Host
/// lists them.

final class BranchParentsProvider
    extends
        $FunctionalProvider<
          AsyncValue<CommitParents>,
          CommitParents,
          FutureOr<CommitParents>
        >
    with $FutureModifier<CommitParents>, $FutureProvider<CommitParents> {
  /// Which commits lead to the newest one of a branch, as far back as the Host
  /// lists them.
  BranchParentsProvider._({
    required BranchParentsFamily super.from,
    required (String, String, {String branch, bool remote, String tip})
    super.argument,
  }) : super(
         retry: neverRetry,
         name: r'branchParentsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$branchParentsHash();

  @override
  String toString() {
    return r'branchParentsProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<CommitParents> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<CommitParents> create(Ref ref) {
    final argument =
        this.argument
            as (String, String, {String branch, bool remote, String tip});
    return branchParents(
      ref,
      argument.$1,
      argument.$2,
      branch: argument.branch,
      remote: argument.remote,
      tip: argument.tip,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is BranchParentsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$branchParentsHash() => r'bcf7835e3b4aa1adfd5cb9fb150aa8918dd4dd8f';

/// Which commits lead to the newest one of a branch, as far back as the Host
/// lists them.

final class BranchParentsFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<CommitParents>,
          (String, String, {String branch, bool remote, String tip})
        > {
  BranchParentsFamily._()
    : super(
        retry: neverRetry,
        name: r'branchParentsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Which commits lead to the newest one of a branch, as far back as the Host
  /// lists them.

  BranchParentsProvider call(
    String runtimeId,
    String workspaceId, {
    required String branch,
    required bool remote,
    required String tip,
  }) => BranchParentsProvider._(
    argument: (
      runtimeId,
      workspaceId,
      branch: branch,
      remote: remote,
      tip: tip,
    ),
    from: this,
  );

  @override
  String toString() => r'branchParentsProvider';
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
