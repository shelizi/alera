// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_merge.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Whether a merge waits to be finished here, and what it is stuck on. Null
/// when the Host cannot merge.

@ProviderFor(workspaceMergeState)
final workspaceMergeStateProvider = WorkspaceMergeStateFamily._();

/// Whether a merge waits to be finished here, and what it is stuck on. Null
/// when the Host cannot merge.

final class WorkspaceMergeStateProvider
    extends
        $FunctionalProvider<
          AsyncValue<MobileGitIntegrationSnapshot?>,
          MobileGitIntegrationSnapshot?,
          FutureOr<MobileGitIntegrationSnapshot?>
        >
    with
        $FutureModifier<MobileGitIntegrationSnapshot?>,
        $FutureProvider<MobileGitIntegrationSnapshot?> {
  /// Whether a merge waits to be finished here, and what it is stuck on. Null
  /// when the Host cannot merge.
  WorkspaceMergeStateProvider._({
    required WorkspaceMergeStateFamily super.from,
    required (String, String) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'workspaceMergeStateProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$workspaceMergeStateHash();

  @override
  String toString() {
    return r'workspaceMergeStateProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<MobileGitIntegrationSnapshot?> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<MobileGitIntegrationSnapshot?> create(Ref ref) {
    final argument = this.argument as (String, String);
    return workspaceMergeState(ref, argument.$1, argument.$2);
  }

  @override
  bool operator ==(Object other) {
    return other is WorkspaceMergeStateProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$workspaceMergeStateHash() =>
    r'0cf46c8b99548229454ce153a798be61c3e88458';

/// Whether a merge waits to be finished here, and what it is stuck on. Null
/// when the Host cannot merge.

final class WorkspaceMergeStateFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<MobileGitIntegrationSnapshot?>,
          (String, String)
        > {
  WorkspaceMergeStateFamily._()
    : super(
        retry: neverRetry,
        name: r'workspaceMergeStateProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Whether a merge waits to be finished here, and what it is stuck on. Null
  /// when the Host cannot merge.

  WorkspaceMergeStateProvider call(String runtimeId, String workspaceId) =>
      WorkspaceMergeStateProvider._(
        argument: (runtimeId, workspaceId),
        from: this,
      );

  @override
  String toString() => r'workspaceMergeStateProvider';
}
