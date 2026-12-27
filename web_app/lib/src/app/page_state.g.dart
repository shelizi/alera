// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'page_state.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// `main` supplies the browser store, which only compiles for the web.

@ProviderFor(pageStateStore)
final pageStateStoreProvider = PageStateStoreProvider._();

/// `main` supplies the browser store, which only compiles for the web.

final class PageStateStoreProvider
    extends $FunctionalProvider<PageStateStore, PageStateStore, PageStateStore>
    with $Provider<PageStateStore> {
  /// `main` supplies the browser store, which only compiles for the web.
  PageStateStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'pageStateStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$pageStateStoreHash();

  @$internal
  @override
  $ProviderElement<PageStateStore> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  PageStateStore create(Ref ref) {
    return pageStateStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(PageStateStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<PageStateStore>(value),
    );
  }
}

String _$pageStateStoreHash() => r'bf5841896356e0249a2349253ebca0016402e876';
