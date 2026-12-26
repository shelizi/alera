import 'dart:async';

import 'package:alera/src/features/account/application/alera_account_providers.dart';
import 'package:alera/src/features/account/domain/account_device.dart';
import 'package:alera/src/features/app_window/application/app_window_providers.dart';
import 'package:alera/src/features/app_window/domain/foreground_parked_refresh.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'account_devices_controller.g.dart';

const Duration accountDevicesInterval = Duration(seconds: 15);

/// Devices of the private cloud account, or null while it is not in use. The
/// server does not announce a new device, so this asks while the window shows.
@Riverpod(keepAlive: true, retry: _noRetry)
class AccountDevicesController extends _$AccountDevicesController {
  bool _refreshing = false;

  @override
  Future<AccountDeviceReport?> build() async {
    final active = ref.watch(
      aleraAccountStatusProvider.select((status) {
        final value = status.value;
        return value != null &&
            value.connected &&
            (value.privateCloud?.enabled ?? false);
      }),
    );
    if (!active) return null;
    final repository = ref.watch(aleraAccountRepositoryProvider);
    final poll = ForegroundParkedRefresh(
      foreground: ref.watch(appForegroundProvider),
      interval: accountDevicesInterval,
      refresh: () => unawaited(refresh()),
    );
    final changes = repository.watchDeviceChanges().listen(
      (_) => unawaited(refresh()),
    );
    ref.onDispose(() {
      poll.dispose();
      unawaited(changes.cancel());
    });
    return repository.devices();
  }

  Future<void> refresh() async {
    if (_refreshing) return;
    _refreshing = true;
    try {
      final next = await AsyncValue.guard<AccountDeviceReport?>(
        ref.read(aleraAccountRepositoryProvider).devices,
      );
      if (ref.mounted) state = next;
    } finally {
      _refreshing = false;
    }
  }

  Future<void> change(AccountDevice device, AccountDeviceAction action) async {
    await ref.read(aleraAccountRepositoryProvider).changeDevice(device, action);
    await refresh();
  }
}

/// The poll already asks again.
Duration? _noRetry(int retryCount, Object error) => null;
