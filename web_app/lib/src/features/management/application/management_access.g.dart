// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'management_access.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(managementDrafts)
final managementDraftsProvider = ManagementDraftsFamily._();

final class ManagementDraftsProvider
    extends
        $FunctionalProvider<
          ManagementDrafts,
          ManagementDrafts,
          ManagementDrafts
        >
    with $Provider<ManagementDrafts> {
  ManagementDraftsProvider._({
    required ManagementDraftsFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'managementDraftsProvider',
         isAutoDispose: false,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$managementDraftsHash();

  @override
  String toString() {
    return r'managementDraftsProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  $ProviderElement<ManagementDrafts> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  ManagementDrafts create(Ref ref) {
    final argument = this.argument as String;
    return managementDrafts(ref, argument);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementDrafts value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementDrafts>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is ManagementDraftsProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$managementDraftsHash() => r'99c0bfd271d29c69f2003d46257194637c834b08';

final class ManagementDraftsFamily extends $Family
    with $FunctionalFamilyOverride<ManagementDrafts, String> {
  ManagementDraftsFamily._()
    : super(
        retry: null,
        name: r'managementDraftsProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: false,
      );

  ManagementDraftsProvider call(String runtimeId) =>
      ManagementDraftsProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'managementDraftsProvider';
}

/// Asks the Host for management access and keeps asking while a page shows it.
/// Bots and the group chat never talk to the Host around it.

@ProviderFor(ManagementAccess)
final managementAccessProvider = ManagementAccessFamily._();

/// Asks the Host for management access and keeps asking while a page shows it.
/// Bots and the group chat never talk to the Host around it.
final class ManagementAccessProvider
    extends $NotifierProvider<ManagementAccess, ManagementScope> {
  /// Asks the Host for management access and keeps asking while a page shows it.
  /// Bots and the group chat never talk to the Host around it.
  ManagementAccessProvider._({
    required ManagementAccessFamily super.from,
    required String super.argument,
  }) : super(
         retry: null,
         name: r'managementAccessProvider',
         isAutoDispose: true,
         dependencies: null,
         $allTransitiveDependencies: null,
       );

  @override
  String debugGetCreateSourceHash() => _$managementAccessHash();

  @override
  String toString() {
    return r'managementAccessProvider'
        ''
        '($argument)';
  }

  @$internal
  @override
  ManagementAccess create() => ManagementAccess();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(ManagementScope value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<ManagementScope>(value),
    );
  }

  @override
  bool operator ==(Object other) {
    return other is ManagementAccessProvider && other.argument == argument;
  }

  @override
  int get hashCode {
    return argument.hashCode;
  }
}

String _$managementAccessHash() => r'8a5890a44528dc952857d1ed37098f9482158da7';

/// Asks the Host for management access and keeps asking while a page shows it.
/// Bots and the group chat never talk to the Host around it.

final class ManagementAccessFamily extends $Family
    with
        $ClassFamilyOverride<
          ManagementAccess,
          ManagementScope,
          ManagementScope,
          ManagementScope,
          String
        > {
  ManagementAccessFamily._()
    : super(
        retry: null,
        name: r'managementAccessProvider',
        dependencies: null,
        $allTransitiveDependencies: null,
        isAutoDispose: true,
      );

  /// Asks the Host for management access and keeps asking while a page shows it.
  /// Bots and the group chat never talk to the Host around it.

  ManagementAccessProvider call(String runtimeId) =>
      ManagementAccessProvider._(argument: runtimeId, from: this);

  @override
  String toString() => r'managementAccessProvider';
}

/// Asks the Host for management access and keeps asking while a page shows it.
/// Bots and the group chat never talk to the Host around it.

abstract class _$ManagementAccess extends $Notifier<ManagementScope> {
  late final _$args = ref.$arg as String;
  String get runtimeId => _$args;

  ManagementScope build(String runtimeId);
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<ManagementScope, ManagementScope>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<ManagementScope, ManagementScope>,
              ManagementScope,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, () => build(_$args));
  }
}
