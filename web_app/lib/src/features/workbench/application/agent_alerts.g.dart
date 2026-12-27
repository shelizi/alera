// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'agent_alerts.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// `main` supplies the browser's, which only compiles for the web.

@ProviderFor(agentAlertPort)
final agentAlertPortProvider = AgentAlertPortProvider._();

/// `main` supplies the browser's, which only compiles for the web.

final class AgentAlertPortProvider
    extends $FunctionalProvider<AgentAlertPort, AgentAlertPort, AgentAlertPort>
    with $Provider<AgentAlertPort> {
  /// `main` supplies the browser's, which only compiles for the web.
  AgentAlertPortProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'agentAlertPortProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$agentAlertPortHash();

  @$internal
  @override
  $ProviderElement<AgentAlertPort> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  AgentAlertPort create(Ref ref) {
    return agentAlertPort(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentAlertPort value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentAlertPort>(value),
    );
  }
}

String _$agentAlertPortHash() => r'46c15a3d1c9fd86911d38e0b133c49af1c55a12f';

/// Which alerts this browser shows. Kept for the next visit.

@ProviderFor(AgentAlertChoices)
final agentAlertChoicesProvider = AgentAlertChoicesProvider._();

/// Which alerts this browser shows. Kept for the next visit.
final class AgentAlertChoicesProvider
    extends $NotifierProvider<AgentAlertChoices, AgentAlertChoice> {
  /// Which alerts this browser shows. Kept for the next visit.
  AgentAlertChoicesProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'agentAlertChoicesProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$agentAlertChoicesHash();

  @$internal
  @override
  AgentAlertChoices create() => AgentAlertChoices();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentAlertChoice value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentAlertChoice>(value),
    );
  }
}

String _$agentAlertChoicesHash() => r'd0b0722ffd2f6f40a8a816b6ec7337a63fd8c8eb';

/// Which alerts this browser shows. Kept for the next visit.

abstract class _$AgentAlertChoices extends $Notifier<AgentAlertChoice> {
  AgentAlertChoice build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<AgentAlertChoice, AgentAlertChoice>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<AgentAlertChoice, AgentAlertChoice>,
              AgentAlertChoice,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}

/// Tells the user about the Agents of one Host while they look elsewhere. Its
/// state is the terminal whose alert was clicked last.

@ProviderFor(AgentAlerts)
final agentAlertsProvider = AgentAlertsFamily._();

/// Tells the user about the Agents of one Host while they look elsewhere. Its
/// state is the terminal whose alert was clicked last.
final class AgentAlertsProvider
    extends $NotifierProvider<AgentAlerts, AgentTabAddress?> {
  /// Tells the user about the Agents of one Host while they look elsewhere. Its
  /// state is the terminal whose alert was clicked last.
  AgentAlertsProvider._({
    required AgentAlertsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'agentAlertsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$agentAlertsHash();

  @override
  String toString() {
    return r'agentAlertsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  AgentAlerts create() => AgentAlerts();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(AgentTabAddress? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<AgentTabAddress?>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is AgentAlertsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$agentAlertsHash() => r'd26ba0ecd7d2a7217fd3c6fd78991c67e52a0f46';

/// Tells the user about the Agents of one Host while they look elsewhere. Its
/// state is the terminal whose alert was clicked last.

final class AgentAlertsFamily extends $Family
    with
        $ClassFamilyOverride<
          AgentAlerts,
          AgentTabAddress?,
          AgentTabAddress?,
          AgentTabAddress?,
          String
        > {
  AgentAlertsFamily._()
    : super(
        retry: null,
        name: r'agentAlertsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Tells the user about the Agents of one Host while they look elsewhere. Its
  /// state is the terminal whose alert was clicked last.

  AgentAlertsProvider call(String runtimeId) =>
      AgentAlertsProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'agentAlertsProvider';
}

/// Tells the user about the Agents of one Host while they look elsewhere. Its
/// state is the terminal whose alert was clicked last.

abstract class _$AgentAlerts extends $Notifier<AgentTabAddress?> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  AgentTabAddress? build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<AgentTabAddress?, AgentTabAddress?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<AgentTabAddress?, AgentTabAddress?>,
              AgentTabAddress?,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
