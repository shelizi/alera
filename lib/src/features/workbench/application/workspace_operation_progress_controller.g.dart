// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workspace_operation_progress_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The removals and sleeps in progress, by workspace id. Kept per workspace so
/// one of them never blocks work elsewhere.

@ProviderFor(WorkspaceOperationProgressController)
final workspaceOperationProgressControllerProvider =
    WorkspaceOperationProgressControllerProvider._();

/// The removals and sleeps in progress, by workspace id. Kept per workspace so
/// one of them never blocks work elsewhere.
final class WorkspaceOperationProgressControllerProvider
    extends
        $NotifierProvider<
          WorkspaceOperationProgressController,
          Map<String, WorkspaceOperationProgress>
        > {
  /// The removals and sleeps in progress, by workspace id. Kept per workspace so
  /// one of them never blocks work elsewhere.
  WorkspaceOperationProgressControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'workspaceOperationProgressControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() =>
      _$workspaceOperationProgressControllerHash();

  @$internal
  @override
  WorkspaceOperationProgressController create() =>
      WorkspaceOperationProgressController();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(Map<String, WorkspaceOperationProgress> value) {
    return $ProviderOverride(
      origin: this,
      providerOverride:
          $SyncValueProvider<Map<String, WorkspaceOperationProgress>>(value),
    );
  }
}

String _$workspaceOperationProgressControllerHash() =>
    r'b8268e5fb33af68ff7cfe80b5904f48b0e1fb12a';

/// The removals and sleeps in progress, by workspace id. Kept per workspace so
/// one of them never blocks work elsewhere.

abstract class _$WorkspaceOperationProgressController
    extends $Notifier<Map<String, WorkspaceOperationProgress>> {
  Map<String, WorkspaceOperationProgress> build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              Map<String, WorkspaceOperationProgress>,
              Map<String, WorkspaceOperationProgress>
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                Map<String, WorkspaceOperationProgress>,
                Map<String, WorkspaceOperationProgress>
              >,
              Map<String, WorkspaceOperationProgress>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
