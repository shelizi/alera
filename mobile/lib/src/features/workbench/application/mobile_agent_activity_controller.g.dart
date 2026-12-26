// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_agent_activity_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Finished turns by tab, or null with a Host that does not keep them for
/// phones.

@ProviderFor(MobileAgentActivityController)
final mobileAgentActivityControllerProvider =
    MobileAgentActivityControllerFamily._();

/// Finished turns by tab, or null with a Host that does not keep them for
/// phones.
final class MobileAgentActivityControllerProvider
    extends
        $AsyncNotifierProvider<
          MobileAgentActivityController,
          Map<String, MobileAgentActivity>?
        > {
  /// Finished turns by tab, or null with a Host that does not keep them for
  /// phones.
  MobileAgentActivityControllerProvider._({
    required MobileAgentActivityControllerFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'mobileAgentActivityControllerProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$mobileAgentActivityControllerHash();

  @override
  String toString() {
    return r'mobileAgentActivityControllerProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  MobileAgentActivityController create() => MobileAgentActivityController();

  @override
  bool operator ==(Object other) {
    return other is MobileAgentActivityControllerProvider &&
        other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$mobileAgentActivityControllerHash() =>
    r'a4dedef88543d2c55a630bd94181486573d709bf';

/// Finished turns by tab, or null with a Host that does not keep them for
/// phones.

final class MobileAgentActivityControllerFamily extends $Family
    with
        $ClassFamilyOverride<
          MobileAgentActivityController,
          AsyncValue<Map<String, MobileAgentActivity>?>,
          Map<String, MobileAgentActivity>?,
          FutureOr<Map<String, MobileAgentActivity>?>,
          String
        > {
  MobileAgentActivityControllerFamily._()
    : super(
        retry: null,
        name: r'mobileAgentActivityControllerProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Finished turns by tab, or null with a Host that does not keep them for
  /// phones.

  MobileAgentActivityControllerProvider call(String hostId) =>
      MobileAgentActivityControllerProvider._(argument: hostId, from: this);

  @override
  String toString() => r'mobileAgentActivityControllerProvider';
}

/// Finished turns by tab, or null with a Host that does not keep them for
/// phones.

abstract class _$MobileAgentActivityController
    extends $AsyncNotifier<Map<String, MobileAgentActivity>?> {
  late final _$args = ref.$arg as String;
  String get hostId => _$args;

  FutureOr<Map<String, MobileAgentActivity>?> build(String hostId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<
              AsyncValue<Map<String, MobileAgentActivity>?>,
              Map<String, MobileAgentActivity>?
            >;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<Map<String, MobileAgentActivity>?>,
                Map<String, MobileAgentActivity>?
              >,
              AsyncValue<Map<String, MobileAgentActivity>?>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
