import 'dart:async';
import 'dart:js_interop';

import 'package:alera_web/src/features/account/infra/kept_session_store.dart';
import 'package:web/web.dart' as web;

/// Session storage survives a reload and ends with the tab. Local storage
/// stays until the user signs out or clears the site data.
KeptSessionStore browserSessionStore() => KeptSessionStore(
  _Storage(web.window.sessionStorage),
  _Storage(web.window.localStorage),
  _holdLock,
);

class const _Storage(final web.Storage _storage) implements TextStorage {
  @override
  String? read(String key) => _storage.getItem(key);
  @override
  void write(String key, String value) => _storage.setItem(key, value);
  @override
  void remove(String key) => _storage.removeItem(key);
}

/// A reload can start before the old page has released its lock.
const _lockTimeout = Duration(seconds: 2);

Future<bool> _holdLock(String owner) {
  final held = Completer<bool>();
  final abort = web.AbortController();
  final timer = Timer(_lockTimeout, () => abort.abort());
  JSPromise<JSAny?> granted(web.Lock? _) {
    timer.cancel();
    held.complete(true);
    return Completer<JSAny?>().future.toJS;
  }

  web.window.navigator.locks
      .request(
        'alera.web.session.$owner',
        web.LockOptions(signal: abort.signal),
        granted.toJS,
      )
      .toDart
      .then(
        (_) {},
        onError: (Object _) {
          if (!held.isCompleted) held.complete(false);
        },
      );
  return held.future;
}
