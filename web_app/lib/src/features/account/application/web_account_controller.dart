import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_session.dart';
import 'package:alera_web/src/features/account/infra/current_device_name.dart';
import 'package:alera_web/src/features/account/infra/device_identity_store.dart';
import 'package:alera_web/src/features/account/infra/web_session_store.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'web_account_controller.g.dart';

/// The page and the private server share one origin, so no CORS is needed.
@Riverpod(keepAlive: true)
HttpAleraCloudApi webCloudApi(Ref ref) {
  final api = HttpAleraCloudApi(
    configuration: AleraCloudConfiguration(baseUri: Uri.parse(Uri.base.origin)),
  );
  ref.onDispose(api.close);
  return api;
}

/// `main` supplies the browser stores, which only compile for the web.
@Riverpod(keepAlive: true)
DeviceIdentityStore deviceIdentityStore(Ref ref) =>
    throw UnimplementedError('Override deviceIdentityStoreProvider.');

@Riverpod(keepAlive: true)
WebSessionStore webSessionStore(Ref ref) =>
    throw UnimplementedError('Override webSessionStoreProvider.');

@Riverpod(keepAlive: true)
class WebAccountController extends _$WebAccountController {
  @override
  WebAccountSession? build() => null;

  Future<void> signIn(
    String login,
    String password, {
    required bool remember,
  }) async {
    _use(
      await WebAccountSession.signIn(
        api: ref.read(webCloudApiProvider),
        identities: ref.read(deviceIdentityStoreProvider),
        store: ref.read(webSessionStoreProvider),
        login: login,
        password: password,
        remember: remember,
        deviceName: currentBrowserDeviceName(),
      ),
    );
  }

  Future<void> restore() async {
    final session = await WebAccountSession.restore(
      api: ref.read(webCloudApiProvider),
      identities: ref.read(deviceIdentityStoreProvider),
      store: ref.read(webSessionStoreProvider),
    );
    if (session != null) _use(session);
  }

  void _use(WebAccountSession session) {
    state = session;
    unawaited(
      session.ended.then((_) {
        if (ref.mounted && identical(state, session)) state = null;
      }),
    );
  }

  Future<void> signOut() async {
    final session = state;
    state = null;
    await session?.signOut();
  }
}

/// Screens offer their own retry; a refused request must not repeat by itself.
Duration? neverRetry(int retryCount, Object error) => null;

@Riverpod(retry: neverRetry)
Future<List<CloudRuntimeProfile>> onlineHosts(Ref ref) async {
  final session = ref.watch(webAccountControllerProvider);
  return session == null ? const [] : session.listHosts();
}

/// Every device of the account, including Hosts that are offline.
@Riverpod(retry: neverRetry)
Future<List<CloudDevice>> accountDevices(Ref ref) async {
  final session = ref.watch(webAccountControllerProvider);
  return session == null ? const [] : session.listDevices();
}
