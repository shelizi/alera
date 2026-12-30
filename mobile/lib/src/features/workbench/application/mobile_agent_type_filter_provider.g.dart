// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_agent_type_filter_provider.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(mobileAgentTypeFilterStore)
final mobileAgentTypeFilterStoreProvider =
    MobileAgentTypeFilterStoreProvider._();

final class MobileAgentTypeFilterStoreProvider
    extends
        $FunctionalProvider<
          AgentTypeFilterStore,
          AgentTypeFilterStore,
          AgentTypeFilterStore
        >
    with $Provider<AgentTypeFilterStore> {
  MobileAgentTypeFilterStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileAgentTypeFilterStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileAgentTypeFilterStoreHash();

  @$internal
  @override
  $ProviderElement<AgentTypeFilterStore> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  AgentTypeFilterStore create(Ref ref) {
    return mobileAgentTypeFilterStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentTypeFilterStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentTypeFilterStore>(value),
    );
  }
}

String _$mobileAgentTypeFilterStoreHash() =>
    r'b379f73e45c8d8eb56c97056b546341be9e39531';

@ProviderFor(mobileAgentTypeFilter)
final mobileAgentTypeFilterProvider = MobileAgentTypeFilterProvider._();

final class MobileAgentTypeFilterProvider
    extends
        $FunctionalProvider<
          AgentTypeFilterController,
          AgentTypeFilterController,
          AgentTypeFilterController
        >
    with $Provider<AgentTypeFilterController> {
  MobileAgentTypeFilterProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileAgentTypeFilterProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileAgentTypeFilterHash();

  @$internal
  @override
  $ProviderElement<AgentTypeFilterController> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  AgentTypeFilterController create(Ref ref) {
    return mobileAgentTypeFilter(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentTypeFilterController value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentTypeFilterController>(value),
    );
  }
}

String _$mobileAgentTypeFilterHash() =>
    r'b2c25ffee62a1f468bb8bca62b63571bdd3830cb';
