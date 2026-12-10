// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_list_visit_cache.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(mobileListVisitCache)
final mobileListVisitCacheProvider = MobileListVisitCacheProvider._();

final class MobileListVisitCacheProvider
    extends
        $FunctionalProvider<
          MobileListVisitCache,
          MobileListVisitCache,
          MobileListVisitCache
        >
    with $Provider<MobileListVisitCache> {
  MobileListVisitCacheProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileListVisitCacheProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileListVisitCacheHash();

  @$internal
  @override
  $ProviderElement<MobileListVisitCache> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  MobileListVisitCache create(Ref ref) {
    return mobileListVisitCache(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileListVisitCache value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileListVisitCache>(value),
    );
  }
}

String _$mobileListVisitCacheHash() =>
    r'61de8b3ef9854607198c3f49edd3fc69e2d97370';
