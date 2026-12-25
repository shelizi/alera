// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'web_account_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// The page and the private server share one origin, so no CORS is needed.

@ProviderFor(webCloudApi)
final webCloudApiProvider = WebCloudApiProvider._();

/// The page and the private server share one origin, so no CORS is needed.

final class WebCloudApiProvider
    extends
        $FunctionalProvider<
          HttpAleraCloudApi,
          HttpAleraCloudApi,
          HttpAleraCloudApi
        >
    with $Provider<HttpAleraCloudApi> {
  /// The page and the private server share one origin, so no CORS is needed.
  WebCloudApiProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'webCloudApiProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$webCloudApiHash();

  @$internal
  @override
  $ProviderElement<HttpAleraCloudApi> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  HttpAleraCloudApi create(Ref ref) {
    return webCloudApi(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(HttpAleraCloudApi value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<HttpAleraCloudApi>(value),
    );
  }
}

String _$webCloudApiHash() => r'bb17c3dfdac0ed9152454511be77cb5aaae3b0a7';

/// `main` supplies the browser stores, which only compile for the web.

@ProviderFor(deviceIdentityStore)
final deviceIdentityStoreProvider = DeviceIdentityStoreProvider._();

/// `main` supplies the browser stores, which only compile for the web.

final class DeviceIdentityStoreProvider
    extends
        $FunctionalProvider<
          DeviceIdentityStore,
          DeviceIdentityStore,
          DeviceIdentityStore
        >
    with $Provider<DeviceIdentityStore> {
  /// `main` supplies the browser stores, which only compile for the web.
  DeviceIdentityStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'deviceIdentityStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$deviceIdentityStoreHash();

  @$internal
  @override
  $ProviderElement<DeviceIdentityStore> $createElement(
    $ProviderPointer pointer,
  ) => $ProviderElement(pointer);

  @override
  DeviceIdentityStore create(Ref ref) {
    return deviceIdentityStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(DeviceIdentityStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<DeviceIdentityStore>(value),
    );
  }
}

String _$deviceIdentityStoreHash() =>
    r'eabc2f89f9b2c344df307c0591896e8c5133c29c';

@ProviderFor(webSessionStore)
final webSessionStoreProvider = WebSessionStoreProvider._();

final class WebSessionStoreProvider
    extends
        $FunctionalProvider<WebSessionStore, WebSessionStore, WebSessionStore>
    with $Provider<WebSessionStore> {
  WebSessionStoreProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'webSessionStoreProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$webSessionStoreHash();

  @$internal
  @override
  $ProviderElement<WebSessionStore> $createElement($ProviderPointer pointer) =>
      $ProviderElement(pointer);

  @override
  WebSessionStore create(Ref ref) {
    return webSessionStore(ref);
  }

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WebSessionStore value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WebSessionStore>(value),
    );
  }
}

String _$webSessionStoreHash() => r'9cccfc0f117923a4ffd045161c31ed07779984ee';

@ProviderFor(WebAccountController)
final webAccountControllerProvider = WebAccountControllerProvider._();

final class WebAccountControllerProvider
    extends $NotifierProvider<WebAccountController, WebAccountSession?> {
  WebAccountControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: null,
        name: r'webAccountControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$webAccountControllerHash();

  @$internal
  @override
  WebAccountController create() => WebAccountController();

  /// {@macro riverpod.override_with_value}
  Override overrideWithValue(WebAccountSession? value) {
    return $ProviderOverride(
      origin: this,
      providerOverride: $SyncValueProvider<WebAccountSession?>(value),
    );
  }
}

String _$webAccountControllerHash() =>
    r'eae92c0382fa83bc55c226faa46b572ce3a336f0';

abstract class _$WebAccountController extends $Notifier<WebAccountSession?> {
  WebAccountSession? build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref = this.ref as $Ref<WebAccountSession?, WebAccountSession?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<WebAccountSession?, WebAccountSession?>,
              WebAccountSession?,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}

@ProviderFor(onlineHosts)
final onlineHostsProvider = OnlineHostsProvider._();

final class OnlineHostsProvider
    extends
        $FunctionalProvider<
          AsyncValue<List<CloudRuntimeProfile>>,
          List<CloudRuntimeProfile>,
          FutureOr<List<CloudRuntimeProfile>>
        >
    with
        $FutureModifier<List<CloudRuntimeProfile>>,
        $FutureProvider<List<CloudRuntimeProfile>> {
  OnlineHostsProvider._()
    : super(
        from: null,
        argument: null,
        retry: neverRetry,
        name: r'onlineHostsProvider',
        isAutoDispose: true,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$onlineHostsHash();

  @$internal
  @override
  $FutureProviderElement<List<CloudRuntimeProfile>> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<List<CloudRuntimeProfile>> create(Ref ref) {
    return onlineHosts(ref);
  }
}

String _$onlineHostsHash() => r'4bdfec334c57281ebd3e310b2a9a38a19888e1c7';

/// Every device of the account, including Hosts that are offline.

@ProviderFor(accountDevices)
final accountDevicesProvider = AccountDevicesProvider._();

/// Every device of the account, including Hosts that are offline.

final class AccountDevicesProvider
    extends
        $FunctionalProvider<
          AsyncValue<List<CloudDevice>>,
          List<CloudDevice>,
          FutureOr<List<CloudDevice>>
        >
    with
        $FutureModifier<List<CloudDevice>>,
        $FutureProvider<List<CloudDevice>> {
  /// Every device of the account, including Hosts that are offline.
  AccountDevicesProvider._()
    : super(
        from: null,
        argument: null,
        retry: neverRetry,
        name: r'accountDevicesProvider',
        isAutoDispose: true,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$accountDevicesHash();

  @$internal
  @override
  $FutureProviderElement<List<CloudDevice>> $createElement(
    $ProviderPointer pointer,
  ) => $FutureProviderElement(pointer);

  @override
  FutureOr<List<CloudDevice>> create(Ref ref) {
    return accountDevices(ref);
  }
}

String _$accountDevicesHash() => r'caa6895503c5323641b45bbd9871546e234765d9';
