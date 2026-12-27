// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'web_language.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// `main` supplies the browser store, which only compiles for the web.

@ProviderFor(webLanguageStore)
final webLanguageStoreProvider = WebLanguageStoreProvider._();

/// `main` supplies the browser store, which only compiles for the web.

final class WebLanguageStoreProvider
    extends
        $FunctionalProvider<
          WebLanguageStore,
          WebLanguageStore,
          WebLanguageStore
        >
    with $Provider<WebLanguageStore> {
  /// `main` supplies the browser store, which only compiles for the web.
  WebLanguageStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'webLanguageStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$webLanguageStoreHash();

  @$internal
  @override
  $ProviderElement<WebLanguageStore> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  WebLanguageStore create(Ref ref) {
    return webLanguageStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WebLanguageStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WebLanguageStore>(value),
    );
  }
}

String _$webLanguageStoreHash() => r'adc1332f33ed83cfb2a332c14b679d6e34153eac';

@ProviderFor(WebLanguage)
final webLanguageProvider = WebLanguageProvider._();

final class WebLanguageProvider
    extends $NotifierProvider<WebLanguage, MobileAppLanguage> {
  WebLanguageProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'webLanguageProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$webLanguageHash();

  @$internal
  @override
  WebLanguage create() => WebLanguage();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileAppLanguage value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileAppLanguage>(value),
    );
  }
}

String _$webLanguageHash() => r'f9d0bfb6f888737219c8aa125bb4bc48e4e9d453';

abstract class _$WebLanguage extends $Notifier<MobileAppLanguage> {
  MobileAppLanguage build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<MobileAppLanguage, MobileAppLanguage>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<MobileAppLanguage, MobileAppLanguage>,
              MobileAppLanguage,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
