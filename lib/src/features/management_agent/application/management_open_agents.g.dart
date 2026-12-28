// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'management_open_agents.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Whether the open Agents report to the group chat. Null until
/// [managementOpenAgentsSync] follows a Host, so nothing here talks to one.

@ProviderFor(ManagementOpenAgents)
final managementOpenAgentsProvider = ManagementOpenAgentsProvider._();

/// Whether the open Agents report to the group chat. Null until
/// [managementOpenAgentsSync] follows a Host, so nothing here talks to one.
final class ManagementOpenAgentsProvider
    extends $NotifierProvider<ManagementOpenAgents, ManagementRoomAgents?> {
  /// Whether the open Agents report to the group chat. Null until
  /// [managementOpenAgentsSync] follows a Host, so nothing here talks to one.
  ManagementOpenAgentsProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementOpenAgentsProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementOpenAgentsHash();

  @$internal
  @override
  ManagementOpenAgents create() => ManagementOpenAgents();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementRoomAgents? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementRoomAgents?>(value),
    );
  }
}

String _$managementOpenAgentsHash() =>
    r'4d23d3b87b09aec58c15e258b3d2cde8f88bcfe6';

/// Whether the open Agents report to the group chat. Null until
/// [managementOpenAgentsSync] follows a Host, so nothing here talks to one.

abstract class _$ManagementOpenAgents extends $Notifier<ManagementRoomAgents?> {
  ManagementRoomAgents? build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<ManagementRoomAgents?, ManagementRoomAgents?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<ManagementRoomAgents?, ManagementRoomAgents?>,
              ManagementRoomAgents?,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}

@ProviderFor(managementOpenAgentsSync)
final managementOpenAgentsSyncProvider = ManagementOpenAgentsSyncProvider._();

final class ManagementOpenAgentsSyncProvider
    extends $FunctionalProvider<void, void, void>
    with $Provider<void> {
  ManagementOpenAgentsSyncProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementOpenAgentsSyncProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementOpenAgentsSyncHash();

  @$internal
  @override
  $ProviderElement<void> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  void create(Ref ref) {
    return managementOpenAgentsSync(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(void value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<void>(value),
    );
  }
}

String _$managementOpenAgentsSyncHash() =>
    r'f80bf3f6a7a51f39ddcc779ae092ca052143a0a6';
