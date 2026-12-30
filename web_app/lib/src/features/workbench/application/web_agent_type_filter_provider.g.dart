// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'web_agent_type_filter_provider.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(webAgentTypeFilterStore)
final webAgentTypeFilterStoreProvider = WebAgentTypeFilterStoreProvider._();

final class WebAgentTypeFilterStoreProvider
    extends
        $FunctionalProvider<
          AgentTypeFilterStore,
          AgentTypeFilterStore,
          AgentTypeFilterStore
        >
    with $Provider<AgentTypeFilterStore> {
  WebAgentTypeFilterStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'webAgentTypeFilterStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$webAgentTypeFilterStoreHash();

  @$internal
  @override
  $ProviderElement<AgentTypeFilterStore> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  AgentTypeFilterStore create(Ref ref) {
    return webAgentTypeFilterStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentTypeFilterStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentTypeFilterStore>(value),
    );
  }
}

String _$webAgentTypeFilterStoreHash() =>
    r'624718886e6d9a24bba9bd4a0dc4cf8f8d909070';

@ProviderFor(webAgentTypeFilter)
final webAgentTypeFilterProvider = WebAgentTypeFilterProvider._();

final class WebAgentTypeFilterProvider
    extends
        $FunctionalProvider<
          AgentTypeFilterController,
          AgentTypeFilterController,
          AgentTypeFilterController
        >
    with $Provider<AgentTypeFilterController> {
  WebAgentTypeFilterProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'webAgentTypeFilterProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$webAgentTypeFilterHash();

  @$internal
  @override
  $ProviderElement<AgentTypeFilterController> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  AgentTypeFilterController create(Ref ref) {
    return webAgentTypeFilter(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentTypeFilterController value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentTypeFilterController>(value),
    );
  }
}

String _$webAgentTypeFilterHash() =>
    r'209430ff590103374c3eb1b2d3242a78dbeca972';
