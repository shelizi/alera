// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_editor_tab_size_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(mobileEditorTabSizeRepository)
final mobileEditorTabSizeRepositoryProvider =
    MobileEditorTabSizeRepositoryProvider._();

final class MobileEditorTabSizeRepositoryProvider
    extends
        $FunctionalProvider<
          MobileEditorTabSizeRepository,
          MobileEditorTabSizeRepository,
          MobileEditorTabSizeRepository
        >
    with $Provider<MobileEditorTabSizeRepository> {
  MobileEditorTabSizeRepositoryProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileEditorTabSizeRepositoryProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileEditorTabSizeRepositoryHash();

  @$internal
  @override
  $ProviderElement<MobileEditorTabSizeRepository> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  MobileEditorTabSizeRepository create(Ref ref) {
    return mobileEditorTabSizeRepository(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileEditorTabSizeRepository value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileEditorTabSizeRepository>(
        value,
      ),
    );
  }
}

String _$mobileEditorTabSizeRepositoryHash() =>
    r'5c809f49804668d6bc9697679f92ef070026c070';

@ProviderFor(MobileEditorTabSizeController)
final mobileEditorTabSizeControllerProvider =
    MobileEditorTabSizeControllerProvider._();

final class MobileEditorTabSizeControllerProvider
    extends $AsyncNotifierProvider<MobileEditorTabSizeController, int> {
  MobileEditorTabSizeControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: _noRetry,
        name: r'mobileEditorTabSizeControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileEditorTabSizeControllerHash();

  @$internal
  @override
  MobileEditorTabSizeController create() => MobileEditorTabSizeController();
}

String _$mobileEditorTabSizeControllerHash() =>
    r'b781e6361e46344a41253fe00f966cd0976587e6';

abstract class _$MobileEditorTabSizeController extends $AsyncNotifier<int> {
  FutureOr<int> build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<AsyncValue<int>, int>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<AsyncValue<int>, int>,
              AsyncValue<int>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
