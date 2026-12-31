// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'mobile_management_memories.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(mobileManagementMemories)
final mobileManagementMemoriesProvider = MobileManagementMemoriesProvider._();

final class MobileManagementMemoriesProvider
    extends
        $FunctionalProvider<
          MobileManagementMemories,
          MobileManagementMemories,
          MobileManagementMemories
        >
    with $Provider<MobileManagementMemories> {
  MobileManagementMemoriesProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'mobileManagementMemoriesProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$mobileManagementMemoriesHash();

  @$internal
  @override
  $ProviderElement<MobileManagementMemories> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  MobileManagementMemories create(Ref ref) {
    return mobileManagementMemories(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(MobileManagementMemories value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<MobileManagementMemories>(value),
    );
  }
}

String _$mobileManagementMemoriesHash() =>
    r'f3246af82ea5af44b1ab79c63aef491ee22d03c4';
