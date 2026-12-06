// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_workspace_browse_cache.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(mobileWorkspaceBrowseCache)
final mobileWorkspaceBrowseCacheProvider =
    MobileWorkspaceBrowseCacheProvider._();

final class MobileWorkspaceBrowseCacheProvider
    extends
        $FunctionalProvider<
          MobileWorkspaceBrowseCache,
          MobileWorkspaceBrowseCache,
          MobileWorkspaceBrowseCache
        >
    with $Provider<MobileWorkspaceBrowseCache> {
  MobileWorkspaceBrowseCacheProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileWorkspaceBrowseCacheProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileWorkspaceBrowseCacheHash();

  @$internal
  @override
  $ProviderElement<MobileWorkspaceBrowseCache> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  MobileWorkspaceBrowseCache create(Ref ref) {
    return mobileWorkspaceBrowseCache(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileWorkspaceBrowseCache value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileWorkspaceBrowseCache>(value),
    );
  }
}

String _$mobileWorkspaceBrowseCacheHash() =>
    r'f6d62edb80901e8609bf0914e9b2af8223c2bcc3';
