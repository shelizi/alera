// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'host_automations.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The automations saved on a Host.

@ProviderFor(hostAutomations)
final hostAutomationsProvider = HostAutomationsFamily._();

/// The automations saved on a Host.

final class HostAutomationsProvider
    extends
        $FunctionalProvider<
          AsyncValue<List<MobileAutomation>>,
          List<MobileAutomation>,
          FutureOr<List<MobileAutomation>>
        >
    with
        $FutureModifier<List<MobileAutomation>>,
        $FutureProvider<List<MobileAutomation>> {
  /// The automations saved on a Host.
  HostAutomationsProvider._({
    required HostAutomationsFamily super.from,
    required (String, {bool includeTrashed}) super.argument,
  }) : super(
         retry: neverRetry,
         name: r'hostAutomationsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$hostAutomationsHash();

  @override
  String toString() {
    return r'hostAutomationsProvider'
        ''
        '$argument';
  }

  @$internal
  @override
  $FutureProviderElement<List<MobileAutomation>> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<List<MobileAutomation>> create(Ref ref) {
    final argument = this.argument as (String, {bool includeTrashed});
    return hostAutomations(
      ref,
      argument.$1,
      includeTrashed: argument.includeTrashed,
    );
  }

  @override
  bool operator ==(Object other) {
    return other is HostAutomationsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$hostAutomationsHash() => r'dbc9a8db41c788d25b9c4668955e2304206e4147';

/// The automations saved on a Host.

final class HostAutomationsFamily extends $Family
    with
        $FunctionalFamilyOverride<
          FutureOr<List<MobileAutomation>>,
          (String, {bool includeTrashed})
        > {
  HostAutomationsFamily._()
    : super(
        retry: neverRetry,
        name: r'hostAutomationsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// The automations saved on a Host.

  HostAutomationsProvider call(
    String runtimeId, {
    required bool includeTrashed,
  }) => HostAutomationsProvider._(
    argument: (runtimeId, includeTrashed: includeTrashed),
    from: this,
  );

  @override
  String toString() => r'hostAutomationsProvider';
}
