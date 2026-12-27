import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/infra/device_identity_store.dart';
import 'package:uuid/uuid.dart';
import 'package:web/web.dart' as web;

/// Keeps the identity in this browser's IndexedDB. The browser generated the
/// private key and never reveals it, not even to script running on this
/// origin: such a script could use the key while the page is open, but could
/// not take it away.
class BrowserDeviceIdentityStore implements DeviceIdentityStore {
  static const _database = 'alera.web';
  static const _table = 'deviceIdentity';
  static const _current = 'current';

  /// Early prototypes kept a readable key here. It counts as exposed, so it is
  /// deleted instead of moved.
  static const _readableKey = 'alera.web.deviceIdentity.v1';

  @override
  Future<BrowserDeviceIdentity> loadOrCreate() async {
    web.window.localStorage.removeItem(_readableKey);
    return _store(replace: false);
  }

  @override
  Future<BrowserDeviceIdentity> replace() => _store(replace: true);

  Future<BrowserDeviceIdentity> _store({required bool replace}) async {
    final database = await _open();
    try {
      if (!replace) {
        final saved = await _read(database);
        if (saved != null) return saved.identity;
      }
      final created = await _create();
      final transaction = database.transaction(_table.toJS, 'readwrite');
      final table = transaction.objectStore(_table);
      // Another tab may have created one meanwhile. Its identity must win, or
      // the approval given to it would be lost.
      if (!replace) {
        final other = await _result(table.get(_current.toJS)) as _Record?;
        if (other != null) return other.identity;
      }
      final committed = _committed(transaction);
      table.put(created, _current.toJS);
      await committed;
      return created.identity;
    } finally {
      database.close();
    }
  }

  static Future<web.IDBDatabase> _open() async {
    final request = web.window.indexedDB.open(_database, 1);
    request.onupgradeneeded = ((web.Event _) {
      (request.result! as web.IDBDatabase).createObjectStore(_table);
    }).toJS;
    return await _result(request) as web.IDBDatabase;
  }

  static Future<_Record?> _read(web.IDBDatabase database) async {
    final table = database
        .transaction(_table.toJS, 'readonly')
        .objectStore(_table);
    return await _result(table.get(_current.toJS)) as _Record?;
  }

  static Future<_Record> _create() async {
    final _KeyPair pair;
    try {
      pair =
          await web.window.crypto.subtle
                  .generateKey('X25519'.toJS, false, ['deriveBits'.toJS].toJS)
                  .toDart
              as _KeyPair;
    } on Object {
      throw StateError(
        'This browser cannot protect a device key. Update it and use HTTPS.',
      );
    }
    final public = await web.window.crypto.subtle
        .exportKey('raw', pair.publicKey)
        .toDart;
    return _Record(
      // The prefix lets device lists tell browsers from phones.
      deviceId: 'web-${const Uuid().v4()}',
      publicKey: (public! as JSArrayBuffer).toDart.asUint8List().toJS,
      privateKey: pair.privateKey,
    );
  }

  static Future<JSAny?> _result(web.IDBRequest request) {
    final completer = Completer<JSAny?>();
    request
      ..onsuccess = ((web.Event _) {
        completer.complete(request.result);
      }).toJS
      ..onerror = ((web.Event _) {
        completer.completeError(_failed(request.error));
      }).toJS;
    return completer.future;
  }

  static Future<void> _committed(web.IDBTransaction transaction) {
    final completer = Completer<void>();
    void fail(web.Event _) {
      if (!completer.isCompleted) {
        completer.completeError(_failed(transaction.error));
      }
    }

    transaction
      ..oncomplete = ((web.Event _) => completer.complete()).toJS
      ..onerror = fail.toJS
      ..onabort = fail.toJS;
    return completer.future;
  }

  static StateError _failed(web.DOMException? error) => LocalizedError(
    'This browser could not store its device key: {reason}.',
    {'reason': error?.name ?? 'unknown'},
  );
}

extension type _Record._(JSObject _) implements JSObject {
  external factory _Record({
    required String deviceId,
    required JSUint8Array publicKey,
    required web.CryptoKey privateKey,
  });

  external String get deviceId;
  external JSUint8Array get publicKey;
  external web.CryptoKey get privateKey;

  BrowserDeviceIdentity get identity => .new(
    deviceId: deviceId,
    key: _BrowserKey(privateKey, .unmodifiable(publicKey.toDart)),
  );
}

class _BrowserKey(
  final web.CryptoKey _privateKey,
  @override final List<int> publicBytes,
) implements RelayIdentity {
  @override
  Future<List<int>> agree(List<int> peerPublicKey) async {
    final subtle = web.window.crypto.subtle;
    try {
      final peer = await subtle
          .importKey(
            'raw',
            Uint8List.fromList(peerPublicKey).toJS,
            'X25519'.toJS,
            false,
            <JSString>[].toJS,
          )
          .toDart;
      final secret = await subtle
          .deriveBits(
            _Agreement(name: 'X25519', public: peer),
            _privateKey,
            256,
          )
          .toDart;
      return secret.toDart.asUint8List();
    } on Object {
      // The browser itself refuses a key that gives an all-zero secret.
      throw const RelayCryptoException('The peer sent an invalid key.');
    }
  }
}

extension type _KeyPair._(JSObject _) implements JSObject {
  external web.CryptoKey get publicKey;
  external web.CryptoKey get privateKey;
}

extension type _Agreement._(JSObject _) implements JSObject {
  external factory _Agreement({
    required String name,
    required web.CryptoKey public,
  });
}
