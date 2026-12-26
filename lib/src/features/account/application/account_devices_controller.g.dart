// GENERATED CODE - DO NOT MODIFY BY HAND

part of 'account_devices_controller.dart';

// **************************************************************************
// RiverpodGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// ignore_for_file: type=lint, type=warning
/// Devices of the private cloud account, or null while it is not in use. The
/// server does not announce a new device, so this asks while the window shows.

@ProviderFor(AccountDevicesController)
final accountDevicesControllerProvider = AccountDevicesControllerProvider._();

/// Devices of the private cloud account, or null while it is not in use. The
/// server does not announce a new device, so this asks while the window shows.
final class AccountDevicesControllerProvider
    extends
        $AsyncNotifierProvider<AccountDevicesController, AccountDeviceReport?> {
  /// Devices of the private cloud account, or null while it is not in use. The
  /// server does not announce a new device, so this asks while the window shows.
  AccountDevicesControllerProvider._()
    : super(
        from: null,
        argument: null,
        retry: _noRetry,
        name: r'accountDevicesControllerProvider',
        isAutoDispose: false,
        dependencies: null,
        $allTransitiveDependencies: null,
      );

  @override
  String debugGetCreateSourceHash() => _$accountDevicesControllerHash();

  @$internal
  @override
  AccountDevicesController create() => AccountDevicesController();
}

String _$accountDevicesControllerHash() =>
    r'7c67f9d681d763d7abb6a5f6d5f85ceedf563c66';

/// Devices of the private cloud account, or null while it is not in use. The
/// server does not announce a new device, so this asks while the window shows.

abstract class _$AccountDevicesController
    extends $AsyncNotifier<AccountDeviceReport?> {
  FutureOr<AccountDeviceReport?> build();
  @$mustCallSuper
  @override
  WhenComplete runBuild() {
    final ref =
        this.ref
            as $Ref<AsyncValue<AccountDeviceReport?>, AccountDeviceReport?>;
    final element =
        ref.element
            as $ClassProviderElement<
              AnyNotifier<
                AsyncValue<AccountDeviceReport?>,
                AccountDeviceReport?
              >,
              AsyncValue<AccountDeviceReport?>,
              Object?,
              Object?
            >;
    return element.handleCreate(ref, build);
  }
}
