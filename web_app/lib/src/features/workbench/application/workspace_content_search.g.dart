// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_content_search.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Lines that contain [query], delivered while the Host is still searching.

@ProviderFor(workspaceContentSearch)
final workspaceContentSearchProvider = WorkspaceContentSearchFamily._();

/// Lines that contain [query], delivered while the Host is still searching.

final class WorkspaceContentSearchProvider
    extends
        $FunctionalProvider<
          AsyncValue<ContentSearchMatches>,
          ContentSearchMatches,
          Stream<ContentSearchMatches>
        >
    with
        $FutureModifier<ContentSearchMatches>,
        $StreamProvider<ContentSearchMatches> {
  /// Lines that contain [query], delivered while the Host is still searching.
  WorkspaceContentSearchProvider._({
    required WorkspaceContentSearchFamily super.from,
    required (String, String, String, {bool caseSensitive}) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceContentSearchProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceContentSearchHash();

  @override
  String toString() {
    return r'workspaceContentSearchProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $StreamProviderElement<ContentSearchMatches> $createElement(
    $ProviderPointer pointer,
  ) => $StreamProviderElement(pointer);

  @override
  Stream<ContentSearchMatches> create(Ref ref) {
    final argument =
        this.argument as (String, String, String, {bool caseSensitive});
    return workspaceContentSearch(
      ref,
      argument.$1,
      argument.$2,
      argument.$3,
      caseSensitive: argument.caseSensitive,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceContentSearchProvider &&
        other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceContentSearchHash() =>
    r'9040fad262e716d2a8a01449e199a8658231a77c';

/// Lines that contain [query], delivered while the Host is still searching.

final class WorkspaceContentSearchFamily extends $Family
    with
        $FunctionalFamilyOverride<
          Stream<ContentSearchMatches>,
          (String, String, String, {bool caseSensitive})
        > {
  WorkspaceContentSearchFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceContentSearchProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Lines that contain [query], delivered while the Host is still searching.

  WorkspaceContentSearchProvider call(
    String runtimeId,
    String workspaceId,
    String query, {
    required bool caseSensitive,
  }) => WorkspaceContentSearchProvider._(
    argument: (runtimeId, workspaceId, query, caseSensitive: caseSensitive),
    from: this,
  );

  @override
  String toString() => r'workspaceContentSearchProvider';
}
