// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'host_settings.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Settings of the Host that make sense from afar. Null with a Host that does
/// not share them.

@ProviderFor(HostSettings)
final hostSettingsProvider = HostSettingsFamily._();

/// Settings of the Host that make sense from afar. Null with a Host that does
/// not share them.
final class HostSettingsProvider
    extends $AsyncNotifierProvider<HostSettings, PortableHostSettings?> {
  /// Settings of the Host that make sense from afar. Null with a Host that does
  /// not share them.
  HostSettingsProvider._({
    required HostSettingsFamily super.from,
    required String super.argument,
  }) : super(
         retry: neverRetry,
         name: r'hostSettingsProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$hostSettingsHash();

  @override
  String toString() {
    return r'hostSettingsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  HostSettings create() => HostSettings();

  @override
  bool operator ==(Object other) {
    return other is HostSettingsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$hostSettingsHash() => r'ef8cc6c2a92970d43b14776ccf637a8341196232';

/// Settings of the Host that make sense from afar. Null with a Host that does
/// not share them.

final class HostSettingsFamily extends $Family
    with
        $ClassFamilyOverride<
          HostSettings,
          AsyncValue<PortableHostSettings?>,
          PortableHostSettings?,
          FutureOr<PortableHostSettings?>,
          String
        > {
  HostSettingsFamily._()
    : super(
        retry: neverRetry,
        name: r'hostSettingsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Settings of the Host that make sense from afar. Null with a Host that does
  /// not share them.

  HostSettingsProvider call(String runtimeId) =>
      HostSettingsProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'hostSettingsProvider';
}

/// Settings of the Host that make sense from afar. Null with a Host that does
/// not share them.

abstract class _$HostSettings extends $AsyncNotifier<PortableHostSettings?> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  FutureOr<PortableHostSettings?> build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<AsyncValue<PortableHostSettings?>, PortableHostSettings?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<PortableHostSettings?>,
                PortableHostSettings?
              >,
              AsyncValue<PortableHostSettings?>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
