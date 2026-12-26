// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'agent_activity_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Finished turns by tab, or null while the Host does not keep them. Nothing
/// here talks to a Host until [agentActivitySync] has found one that does.

@ProviderFor(AgentActivityController)
final agentActivityControllerProvider = AgentActivityControllerProvider._();

/// Finished turns by tab, or null while the Host does not keep them. Nothing
/// here talks to a Host until [agentActivitySync] has found one that does.
final class AgentActivityControllerProvider
    extends
        $NotifierProvider<
          AgentActivityController,
          Map<String, AgentActivityEntry>?
        > {
  /// Finished turns by tab, or null while the Host does not keep them. Nothing
  /// here talks to a Host until [agentActivitySync] has found one that does.
  AgentActivityControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'agentActivityControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$agentActivityControllerHash();

  @$internal
  @override
  AgentActivityController create() => AgentActivityController();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(Map<String, AgentActivityEntry>? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<Map<String, AgentActivityEntry>?>(
        value,
      ),
    );
  }
}

String _$agentActivityControllerHash() =>
    r'7a8bd450f09d218d088f2ed4f1a9f7bdb06c5149';

/// Finished turns by tab, or null while the Host does not keep them. Nothing
/// here talks to a Host until [agentActivitySync] has found one that does.

abstract class _$AgentActivityController
    extends $Notifier<Map<String, AgentActivityEntry>?> {
  Map<String, AgentActivityEntry>? build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              Map<String, AgentActivityEntry>?,
              Map<String, AgentActivityEntry>?
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                Map<String, AgentActivityEntry>?,
                Map<String, AgentActivityEntry>?
              >,
              Map<String, AgentActivityEntry>?,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}

@ProviderFor(agentActivitySync)
final agentActivitySyncProvider = AgentActivitySyncProvider._();

final class AgentActivitySyncProvider
    extends $FunctionalProvider<void, void, void>
    with $Provider<void> {
  AgentActivitySyncProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'agentActivitySyncProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$agentActivitySyncHash();

  @$internal
  @override
  $ProviderElement<void> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  void create(Ref ref) {
    return agentActivitySync(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(void value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<void>(value),
    );
  }
}

String _$agentActivitySyncHash() => r'94b4f311cf53830ea9cba9b538ca6c769c40f619';
