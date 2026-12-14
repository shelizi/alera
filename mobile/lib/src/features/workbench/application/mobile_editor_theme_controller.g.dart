// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_editor_theme_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(mobileEditorThemeRepository)
final mobileEditorThemeRepositoryProvider =
    MobileEditorThemeRepositoryProvider._();

final class MobileEditorThemeRepositoryProvider
    extends
        $FunctionalProvider<
          MobileEditorThemeRepository,
          MobileEditorThemeRepository,
          MobileEditorThemeRepository
        >
    with $Provider<MobileEditorThemeRepository> {
  MobileEditorThemeRepositoryProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileEditorThemeRepositoryProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileEditorThemeRepositoryHash();

  @$internal
  @override
  $ProviderElement<MobileEditorThemeRepository> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  MobileEditorThemeRepository create(Ref ref) {
    return mobileEditorThemeRepository(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileEditorThemeRepository value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileEditorThemeRepository>(value),
    );
  }
}

String _$mobileEditorThemeRepositoryHash() =>
    r'd3e5757bbd04f00efb0c6a0f68250f608337ec0a';

@ProviderFor(MobileEditorThemeController)
final mobileEditorThemeControllerProvider =
    MobileEditorThemeControllerProvider._();

final class MobileEditorThemeControllerProvider
    extends $AsyncNotifierProvider<MobileEditorThemeController, String> {
  MobileEditorThemeControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: _noRetry,
        name: r'mobileEditorThemeControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileEditorThemeControllerHash();

  @$internal
  @override
  MobileEditorThemeController create() => MobileEditorThemeController();
}

String _$mobileEditorThemeControllerHash() =>
    r'13994ed1fba554ca7bc11100ad42eb5541820bf9';

abstract class _$MobileEditorThemeController extends $AsyncNotifier<String> {
  FutureOr<String> build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<AsyncValue<String>, String>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<AsyncValue<String>, String>,
              AsyncValue<String>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
