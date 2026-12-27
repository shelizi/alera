import 'dart:async';

import 'package:alera_web/src/features/account/infra/web_session_store.dart';
import 'package:uuid/uuid.dart';

/// One of the browser's key-value stores.
abstract interface class TextStorage {
  String? read(String key);
  void write(String key, String value);
  void remove(String key);
}

/// Keeps a session in [_tab], which ends with the tab, or in [_browser] when
/// the user asked to be remembered.
///
/// Two tabs using one rotating refresh token would make the server revoke
/// both, so each tab holds a lock on the session it uses. A duplicated tab and
/// a second window therefore find nothing to resume.
class KeptSessionStore(
  final TextStorage _tab,
  final TextStorage _browser,

  /// Locks a name until the page goes away. False if another tab has it.
  final Future<bool> Function(String owner) _hold,
) implements WebSessionStore {
  static const _sessionKey = 'alera.web.session.v1';
  static const _ownerKey = 'alera.web.sessionOwner.v1';

  String? _owner;

  @override
  bool remembered = false;

  @override
  bool openElsewhere = false;

  @override
  Future<String?> load() async {
    if (await _loadFrom(_tab) case final session?) return session;
    _remove(_tab);
    final session = await _loadFrom(_browser);
    remembered = session != null;
    openElsewhere = session == null && _browser.read(_ownerKey) != null;
    return session;
  }

  Future<String?> _loadFrom(TextStorage storage) async {
    final owner = storage.read(_ownerKey);
    if (owner == null || !await _hold(owner)) return null;
    // Waiting for the lock takes a moment in which the tab before this one may
    // have saved newer tokens, or signed out.
    if (storage.read(_ownerKey) != owner) return null;
    final session = storage.read(_sessionKey);
    if (session != null) _owner = owner;
    return session;
  }

  @override
  void save(String session, {bool? remember}) {
    var owner = _owner;
    if (owner == null) {
      owner = _owner = const Uuid().v4();
      unawaited(_hold(owner));
    }
    // Another tab may have been told to remember its own session since.
    remembered = remember ?? (remembered && _ownsBrowser);
    if (remembered) {
      _remove(_tab);
    } else if (_ownsBrowser) {
      _remove(_browser);
    }
    (remembered ? _browser : _tab)
      ..write(_ownerKey, owner)
      ..write(_sessionKey, session);
  }

  @override
  void clear() {
    _remove(_tab);
    if (_ownsBrowser) _remove(_browser);
    remembered = false;
  }

  bool get _ownsBrowser => _owner != null && _browser.read(_ownerKey) == _owner;

  static void _remove(TextStorage storage) => storage
    ..remove(_sessionKey)
    ..remove(_ownerKey);
}
