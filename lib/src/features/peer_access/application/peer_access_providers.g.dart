// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'peer_access_providers.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(peerAccessRepository)
final peerAccessRepositoryProvider = PeerAccessRepositoryProvider._();

final class PeerAccessRepositoryProvider
    extends
        $FunctionalProvider<
          RuntimePeerAccessRepository,
          RuntimePeerAccessRepository,
          RuntimePeerAccessRepository
        >
    with $Provider<RuntimePeerAccessRepository> {
  PeerAccessRepositoryProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'peerAccessRepositoryProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$peerAccessRepositoryHash();

  @$internal
  @override
  $ProviderElement<RuntimePeerAccessRepository> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  RuntimePeerAccessRepository create(Ref ref) {
    return peerAccessRepository(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(RuntimePeerAccessRepository value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<RuntimePeerAccessRepository>(value),
    );
  }
}

String _$peerAccessRepositoryHash() =>
    r'ed5654455b34db72d2579e503bff789ce37dcdb9';

@ProviderFor(peerAccessStatus)
final peerAccessStatusProvider = PeerAccessStatusProvider._();

final class PeerAccessStatusProvider
    extends
        $FunctionalProvider<
          AsyncValue<PeerAccessStatus>,
          PeerAccessStatus,
          Stream<PeerAccessStatus>
        >
    with $FutureModifier<PeerAccessStatus>, $StreamProvider<PeerAccessStatus> {
  PeerAccessStatusProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'peerAccessStatusProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$peerAccessStatusHash();

  @$internal
  @override
  $StreamProviderElement<PeerAccessStatus> $createElement(
    $ProviderPointer pointer,
  ) => $StreamProviderElement(pointer);

  @override
  Stream<PeerAccessStatus> create(Ref ref) {
    return peerAccessStatus(ref);
  }
}

String _$peerAccessStatusHash() => r'c79c61a1b82e7e16bc44f9c2a2b08cf26fbb02f1';
