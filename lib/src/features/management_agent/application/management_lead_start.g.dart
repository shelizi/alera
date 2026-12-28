// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'management_lead_start.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The lead of the group chat is there from the start of the app. A new Host
/// is looked at again, because it may be another one.

@ProviderFor(managementLeadStart)
final managementLeadStartProvider = ManagementLeadStartProvider._();

/// The lead of the group chat is there from the start of the app. A new Host
/// is looked at again, because it may be another one.

final class ManagementLeadStartProvider
    extends $FunctionalProvider<void, void, void>
    with $Provider<void> {
  /// The lead of the group chat is there from the start of the app. A new Host
  /// is looked at again, because it may be another one.
  ManagementLeadStartProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'managementLeadStartProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$managementLeadStartHash();

  @$internal
  @override
  $ProviderElement<void> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  void create(Ref ref) {
    return managementLeadStart(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(void value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<void>(value),
    );
  }
}

String _$managementLeadStartHash() =>
    r'f6c8ade0c3fd46f02554f597ac77d1998fb357f6';
