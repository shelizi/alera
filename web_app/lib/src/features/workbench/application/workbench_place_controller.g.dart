// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workbench_place_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// `main` supplies the browser store, which only compiles for the web.

@ProviderFor(workbenchPlaceStore)
final workbenchPlaceStoreProvider = WorkbenchPlaceStoreProvider._();

/// `main` supplies the browser store, which only compiles for the web.

final class WorkbenchPlaceStoreProvider
    extends
        $FunctionalProvider<
          WorkbenchPlaceStore,
          WorkbenchPlaceStore,
          WorkbenchPlaceStore
        >
    with $Provider<WorkbenchPlaceStore> {
  /// `main` supplies the browser store, which only compiles for the web.
  WorkbenchPlaceStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'workbenchPlaceStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$workbenchPlaceStoreHash();

  @$internal
  @override
  $ProviderElement<WorkbenchPlaceStore> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  WorkbenchPlaceStore create(Ref ref) {
    return workbenchPlaceStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WorkbenchPlaceStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WorkbenchPlaceStore>(value),
    );
  }
}

String _$workbenchPlaceStoreHash() =>
    r'898ec55dd752454be565071c47bcf7ae70d5d192';

@ProviderFor(WorkbenchPlaceController)
final workbenchPlaceControllerProvider = WorkbenchPlaceControllerProvider._();

final class WorkbenchPlaceControllerProvider
    extends $NotifierProvider<WorkbenchPlaceController, WorkbenchPlace?> {
  WorkbenchPlaceControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'workbenchPlaceControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$workbenchPlaceControllerHash();

  @$internal
  @override
  WorkbenchPlaceController create() => WorkbenchPlaceController();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WorkbenchPlace? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WorkbenchPlace?>(value),
    );
  }
}

String _$workbenchPlaceControllerHash() =>
    r'ef8f3c8d97c234977b325d68a1b15c5ab1b8851f';

abstract class _$WorkbenchPlaceController extends $Notifier<WorkbenchPlace?> {
  WorkbenchPlace? build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<WorkbenchPlace?, WorkbenchPlace?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<WorkbenchPlace?, WorkbenchPlace?>,
              WorkbenchPlace?,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
