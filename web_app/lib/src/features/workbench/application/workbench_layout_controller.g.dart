// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'workbench_layout_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// `main` supplies the browser store, which only compiles for the web.

@ProviderFor(workbenchLayoutStore)
final workbenchLayoutStoreProvider = WorkbenchLayoutStoreProvider._();

/// `main` supplies the browser store, which only compiles for the web.

final class WorkbenchLayoutStoreProvider
    extends
        $FunctionalProvider<
          WorkbenchLayoutStore,
          WorkbenchLayoutStore,
          WorkbenchLayoutStore
        >
    with $Provider<WorkbenchLayoutStore> {
  /// `main` supplies the browser store, which only compiles for the web.
  WorkbenchLayoutStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'workbenchLayoutStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$workbenchLayoutStoreHash();

  @$internal
  @override
  $ProviderElement<WorkbenchLayoutStore> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  WorkbenchLayoutStore create(Ref ref) {
    return workbenchLayoutStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WorkbenchLayoutStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WorkbenchLayoutStore>(value),
    );
  }
}

String _$workbenchLayoutStoreHash() =>
    r'900feab11998d669a8cc513e2331d23f3e111fd2';

@ProviderFor(WorkbenchLayoutController)
final workbenchLayoutControllerProvider = WorkbenchLayoutControllerProvider._();

final class WorkbenchLayoutControllerProvider
    extends $NotifierProvider<WorkbenchLayoutController, WorkbenchLayout> {
  WorkbenchLayoutControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'workbenchLayoutControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$workbenchLayoutControllerHash();

  @$internal
  @override
  WorkbenchLayoutController create() => WorkbenchLayoutController();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WorkbenchLayout value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WorkbenchLayout>(value),
    );
  }
}

String _$workbenchLayoutControllerHash() =>
    r'1f7a1e08437ddc7d88a35c7b695fafb5386d88e2';

abstract class _$WorkbenchLayoutController extends $Notifier<WorkbenchLayout> {
  WorkbenchLayout build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<WorkbenchLayout, WorkbenchLayout>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<WorkbenchLayout, WorkbenchLayout>,
              WorkbenchLayout,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}

/// The page in the middle. Every visit starts with the terminals, but a reload
/// stays where it was.

@ProviderFor(CurrentWorkbenchView)
final currentWorkbenchViewProvider = CurrentWorkbenchViewProvider._();

/// The page in the middle. Every visit starts with the terminals, but a reload
/// stays where it was.
final class CurrentWorkbenchViewProvider
    extends $NotifierProvider<CurrentWorkbenchView, WorkbenchView> {
  /// The page in the middle. Every visit starts with the terminals, but a reload
  /// stays where it was.
  CurrentWorkbenchViewProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'currentWorkbenchViewProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$currentWorkbenchViewHash();

  @$internal
  @override
  CurrentWorkbenchView create() => CurrentWorkbenchView();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WorkbenchView value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WorkbenchView>(value),
    );
  }
}

String _$currentWorkbenchViewHash() =>
    r'f1235c635e5dbefa2882252229eed2fe7025a198';

/// The page in the middle. Every visit starts with the terminals, but a reload
/// stays where it was.

abstract class _$CurrentWorkbenchView extends $Notifier<WorkbenchView> {
  WorkbenchView build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<WorkbenchView, WorkbenchView>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<WorkbenchView, WorkbenchView>,
              WorkbenchView,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
