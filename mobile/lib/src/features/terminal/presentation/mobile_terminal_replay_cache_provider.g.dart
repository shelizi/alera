// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_terminal_replay_cache_provider.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// One bounded cache per app ProviderContainer, independent of workspace routes.
/// This never watches host connections or keeps a PTY or connection alive.

@ProviderFor(mobileTerminalReplayCache)
final mobileTerminalReplayCacheProvider = MobileTerminalReplayCacheProvider._();

/// One bounded cache per app ProviderContainer, independent of workspace routes.
/// This never watches host connections or keeps a PTY or connection alive.

final class MobileTerminalReplayCacheProvider
    extends
        $FunctionalProvider<
          MobileTerminalReplayCache,
          MobileTerminalReplayCache,
          MobileTerminalReplayCache
        >
    with $Provider<MobileTerminalReplayCache> {
  /// One bounded cache per app ProviderContainer, independent of workspace routes.
  /// This never watches host connections or keeps a PTY or connection alive.
  MobileTerminalReplayCacheProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileTerminalReplayCacheProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileTerminalReplayCacheHash();

  @$internal
  @override
  $ProviderElement<MobileTerminalReplayCache> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  MobileTerminalReplayCache create(Ref ref) {
    return mobileTerminalReplayCache(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileTerminalReplayCache value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileTerminalReplayCache>(value),
    );
  }
}

String _$mobileTerminalReplayCacheHash() =>
    r'2ab35d3cad4e897b3db1d63bf91d7bde80ddc173';
