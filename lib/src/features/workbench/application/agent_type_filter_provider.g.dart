// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'agent_type_filter_provider.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(agentTypeFilterStore)
final agentTypeFilterStoreProvider = AgentTypeFilterStoreProvider._();

final class AgentTypeFilterStoreProvider
    extends
        $FunctionalProvider<
          AgentTypeFilterStore,
          AgentTypeFilterStore,
          AgentTypeFilterStore
        >
    with $Provider<AgentTypeFilterStore> {
  AgentTypeFilterStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'agentTypeFilterStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$agentTypeFilterStoreHash();

  @$internal
  @override
  $ProviderElement<AgentTypeFilterStore> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  AgentTypeFilterStore create(Ref ref) {
    return agentTypeFilterStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentTypeFilterStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentTypeFilterStore>(value),
    );
  }
}

String _$agentTypeFilterStoreHash() =>
    r'a8863f563bc81858fe23cc5758b3c815c4a56e56';

@ProviderFor(agentTypeFilter)
final agentTypeFilterProvider = AgentTypeFilterProvider._();

final class AgentTypeFilterProvider
    extends
        $FunctionalProvider<
          AgentTypeFilterHandle,
          AgentTypeFilterHandle,
          AgentTypeFilterHandle
        >
    with $Provider<AgentTypeFilterHandle> {
  AgentTypeFilterProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'agentTypeFilterProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$agentTypeFilterHash();

  @$internal
  @override
  $ProviderElement<AgentTypeFilterHandle> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  AgentTypeFilterHandle create(Ref ref) {
    return agentTypeFilter(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentTypeFilterHandle value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentTypeFilterHandle>(value),
    );
  }
}

String _$agentTypeFilterHash() => r'195145def34a4367d181a83fa52498f3f851d70e';
