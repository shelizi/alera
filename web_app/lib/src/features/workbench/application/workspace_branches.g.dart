// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_branches.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Everything about the branches of a workspace. In a repository with many
/// branches this takes the Host seconds, because it compares each of them with
/// the current one.

@ProviderFor(branchCatalog)
final branchCatalogProvider = BranchCatalogFamily._();

/// Everything about the branches of a workspace. In a repository with many
/// branches this takes the Host seconds, because it compares each of them with
/// the current one.

final class BranchCatalogProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileLocalBranchCatalog>,
          MobileLocalBranchCatalog,
          FutureOr<MobileLocalBranchCatalog>
        >
    with
        $FutureModifier<MobileLocalBranchCatalog>,
        $FutureProvider<MobileLocalBranchCatalog> {
  /// Everything about the branches of a workspace. In a repository with many
  /// branches this takes the Host seconds, because it compares each of them with
  /// the current one.
  BranchCatalogProvider._({
    required BranchCatalogFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'branchCatalogProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$branchCatalogHash();

  @override
  String toString() {
    return r'branchCatalogProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileLocalBranchCatalog> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileLocalBranchCatalog> create(Ref ref) {
    final argument = this.argument as (String, String);
    return branchCatalog(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is BranchCatalogProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$branchCatalogHash() => r'fc766f6369f89321a99e8343f76638d7f11abdb9';

/// Everything about the branches of a workspace. In a repository with many
/// branches this takes the Host seconds, because it compares each of them with
/// the current one.

final class BranchCatalogFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileLocalBranchCatalog>,
          (String, String)
        > {
  BranchCatalogFamily._()
    : super(
        retry: neverRetry,
        name: r'branchCatalogProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Everything about the branches of a workspace. In a repository with many
  /// branches this takes the Host seconds, because it compares each of them with
  /// the current one.

  BranchCatalogProvider call(String runtimeId, String workspaceId) =>
      BranchCatalogProvider._(argument: (runtimeId, workspaceId), from: this);

  @override
  String toString() => r'branchCatalogProvider';
}

/// The names of all branches. They come with any page of the history, long
/// before the [branchCatalog].

@ProviderFor(branchNames)
final branchNamesProvider = BranchNamesFamily._();

/// The names of all branches. They come with any page of the history, long
/// before the [branchCatalog].

final class BranchNamesProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileWorkspaceGitHistory>,
          MobileWorkspaceGitHistory,
          FutureOr<MobileWorkspaceGitHistory>
        >
    with
        $FutureModifier<MobileWorkspaceGitHistory>,
        $FutureProvider<MobileWorkspaceGitHistory> {
  /// The names of all branches. They come with any page of the history, long
  /// before the [branchCatalog].
  BranchNamesProvider._({
    required BranchNamesFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'branchNamesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$branchNamesHash();

  @override
  String toString() {
    return r'branchNamesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileWorkspaceGitHistory> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileWorkspaceGitHistory> create(Ref ref) {
    final argument = this.argument as (String, String);
    return branchNames(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is BranchNamesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$branchNamesHash() => r'86ba178e2555c5886daa82fef5cf0f764d2bbf70';

/// The names of all branches. They come with any page of the history, long
/// before the [branchCatalog].

final class BranchNamesFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileWorkspaceGitHistory>,
          (String, String)
        > {
  BranchNamesFamily._()
    : super(
        retry: neverRetry,
        name: r'branchNamesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The names of all branches. They come with any page of the history, long
  /// before the [branchCatalog].

  BranchNamesProvider call(String runtimeId, String workspaceId) =>
      BranchNamesProvider._(argument: (runtimeId, workspaceId), from: this);

  @override
  String toString() => r'branchNamesProvider';
}

/// Null when the Host does not share favorites.

@ProviderFor(branchFavorites)
final branchFavoritesProvider = BranchFavoritesFamily._();

/// Null when the Host does not share favorites.

final class BranchFavoritesProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileProjectBranchFavorites?>,
          MobileProjectBranchFavorites?,
          FutureOr<MobileProjectBranchFavorites?>
        >
    with
        $FutureModifier<MobileProjectBranchFavorites?>,
        $FutureProvider<MobileProjectBranchFavorites?> {
  /// Null when the Host does not share favorites.
  BranchFavoritesProvider._({
    required BranchFavoritesFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'branchFavoritesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$branchFavoritesHash();

  @override
  String toString() {
    return r'branchFavoritesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileProjectBranchFavorites?> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileProjectBranchFavorites?> create(Ref ref) {
    final argument = this.argument as (String, String);
    return branchFavorites(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is BranchFavoritesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$branchFavoritesHash() => r'cdb131d7fb32732cad4fb7f49ec1cd86eb62079a';

/// Null when the Host does not share favorites.

final class BranchFavoritesFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileProjectBranchFavorites?>,
          (String, String)
        > {
  BranchFavoritesFamily._()
    : super(
        retry: neverRetry,
        name: r'branchFavoritesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Null when the Host does not share favorites.

  BranchFavoritesProvider call(String runtimeId, String projectId) =>
      BranchFavoritesProvider._(argument: (runtimeId, projectId), from: this);

  @override
  String toString() => r'branchFavoritesProvider';
}

/// The branches a new workspace of a project can start from. Those of a
/// [workspaceId] in the project are the same, and the Host finds them sooner.

@ProviderFor(projectBranches)
final projectBranchesProvider = ProjectBranchesFamily._();

/// The branches a new workspace of a project can start from. Those of a
/// [workspaceId] in the project are the same, and the Host finds them sooner.

final class ProjectBranchesProvider
    extends
        $FunctionalProvider<
          AsyncValue<ProjectBranches>,
          ProjectBranches,
          FutureOr<ProjectBranches>
        >
    with $FutureModifier<ProjectBranches>, $FutureProvider<ProjectBranches> {
  /// The branches a new workspace of a project can start from. Those of a
  /// [workspaceId] in the project are the same, and the Host finds them sooner.
  ProjectBranchesProvider._({
    required ProjectBranchesFamily super.from,
    required (String, String, {String? workspaceId}) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'projectBranchesProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$projectBranchesHash();

  @override
  String toString() {
    return r'projectBranchesProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<ProjectBranches> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<ProjectBranches> create(Ref ref) {
    final argument = this.argument as (String, String, {String? workspaceId});
    return projectBranches(
      ref,
      argument.$1,
      argument.$2,
      workspaceId: argument.workspaceId,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is ProjectBranchesProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$projectBranchesHash() => r'9e217338d3053626cd31d058f93b8cfa3c99ab2b';

/// The branches a new workspace of a project can start from. Those of a
/// [workspaceId] in the project are the same, and the Host finds them sooner.

final class ProjectBranchesFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<ProjectBranches>,
          (String, String, {String? workspaceId})
        > {
  ProjectBranchesFamily._()
    : super(
        retry: neverRetry,
        name: r'projectBranchesProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The branches a new workspace of a project can start from. Those of a
  /// [workspaceId] in the project are the same, and the Host finds them sooner.

  ProjectBranchesProvider call(
    String runtimeId,
    String projectId, {
    required String? workspaceId,
  }) => ProjectBranchesProvider._(
    argument: (runtimeId, projectId, workspaceId: workspaceId),
    from: this,
  );

  @override
  String toString() => r'projectBranchesProvider';
}
