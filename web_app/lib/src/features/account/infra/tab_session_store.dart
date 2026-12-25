import 'dart:async';
import 'dart:js_interop';

import 'package:alera_web/src/features/account/infra/web_session_store.dart';
import 'package:uuid/uuid.dart';
import 'package:web/web.dart' as web;

/// Session storage survives a reload and ends with the tab. Duplicating a tab
/// copies it, and two tabs using one rotating refresh token would make the
/// server revoke both, so each tab holds a lock on the session it uses.
class TabSessionStore implements WebSessionStore {
  static const _sessionKey = 'alera.web.session.v1';
  static const _ownerKey = 'alera.web.sessionOwner.v1';

  /// A reload can start before the old page has released its lock.
  static const _lockTimeout = Duration(seconds: 2);

  String? _owner;

  @override
  Future<String?> load() async {
    final storage = web.window.sessionStorage;
    final session = storage.getItem(_sessionKey);
    final owner = storage.getItem(_ownerKey);
    if (session == null || owner == null || !await _hold(owner)) {
      clear();
      return null;
    }
    _owner = owner;
    return session;
  }

  @override
  void save(String session) {
    final storage = web.window.sessionStorage;
    var owner = _owner;
    if (owner == null) {
      owner = _owner = const Uuid().v4();
      unawaited(_hold(owner));
    }
    storage
      ..setItem(_ownerKey, owner)
      ..setItem(_sessionKey, session);
  }

  @override
  void clear() => web.window.sessionStorage
    ..removeItem(_sessionKey)
    ..removeItem(_ownerKey);

  /// Holds the lock until this page goes away. False if another tab has it.
  Future<bool> _hold(String owner) {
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
}
