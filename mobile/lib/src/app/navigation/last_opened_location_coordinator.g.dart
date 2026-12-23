// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'last_opened_location_coordinator.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning

@ProviderFor(lastOpenedLocationStore)
final lastOpenedLocationStoreProvider = LastOpenedLocationStoreProvider._();

final class LastOpenedLocationStoreProvider
    extends
        $FunctionalProvider<
          LastOpenedLocationStore,
          LastOpenedLocationStore,
          LastOpenedLocationStore
        >
    with $Provider<LastOpenedLocationStore> {
  LastOpenedLocationStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'lastOpenedLocationStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$lastOpenedLocationStoreHash();

  @$internal
  @override
  $ProviderElement<LastOpenedLocationStore> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  LastOpenedLocationStore create(Ref ref) {
    return lastOpenedLocationStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(LastOpenedLocationStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<LastOpenedLocationStore>(value),
    );
  }
}

String _$lastOpenedLocationStoreHash() =>
    r'e797d6a986509df835c0e04f6cd01e315f827e12';

@ProviderFor(lastOpenedLocationCoordinator)
final lastOpenedLocationCoordinatorProvider =
    LastOpenedLocationCoordinatorProvider._();

final class LastOpenedLocationCoordinatorProvider
    extends
        $FunctionalProvider<
          LastOpenedLocationCoordinator,
          LastOpenedLocationCoordinator,
          LastOpenedLocationCoordinator
        >
    with $Provider<LastOpenedLocationCoordinator> {
  LastOpenedLocationCoordinatorProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'lastOpenedLocationCoordinatorProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$lastOpenedLocationCoordinatorHash();

  @$internal
  @override
  $ProviderElement<LastOpenedLocationCoordinator> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  LastOpenedLocationCoordinator create(Ref ref) {
    return lastOpenedLocationCoordinator(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(LastOpenedLocationCoordinator value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<LastOpenedLocationCoordinator>(
        value,
      ),
    );
  }
}

String _$lastOpenedLocationCoordinatorHash() =>
    r'b95c08f8b130fad09dc3a8068c474e2423666b9e';
