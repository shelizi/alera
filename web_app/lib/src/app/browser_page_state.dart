import 'dart:convert';
import 'dart:js_interop';

import 'package:alera_web/src/app/page_state.dart';
import 'package:web/web.dart' as web;

/// Session storage, so every browser tab brings back its own state and closing
/// the tab forgets it.
class BrowserPageState implements PageStateStore {
  static const _prefix = 'alera.web.page.v1/';

  web.Storage get _storage => web.window.sessionStorage;

  @override
  Object? read(String key) {
    final saved = _storage.getItem('$_prefix$key');
    try {
      return saved == null ? null : jsonDecode(saved);
    } on FormatException {
      return null;
    }
  }

  @override
  void write(String key, Object? value) {
    // An older copy must not come back when the new one does not fit.
    _storage.removeItem('$_prefix$key');
    if (value == null) return;
    try {
      _storage.setItem('$_prefix$key', jsonEncode(value));
    } on Object {
      // The storage is full. The page works on without this record.
    }
  }

  @override
  bool keep(String key, Object value) {
    try {
      // Replaces the earlier one only when it fits.
      _storage.setItem('$_prefix$key', jsonEncode(value));
      return true;
    } on Object {
      return false;
    }
  }

  @override
  void clear() {
    final keys = [
      for (var index = 0; index < _storage.length; index++)
        ?_storage.key(index),
    ];
    for (final key in keys) {
      if (key.startsWith(_prefix)) _storage.removeItem(key);
    }
  }
}

/// Calls [save] when the page is about to be reloaded, closed or put aside.
/// Large records are only written then.
void onPageHidden(void Function() save) {
  final listener = ((web.Event _) {
    if (web.document.visibilityState == 'hidden') save();
  }).toJS;
  web.document.addEventListener('visibilitychange', listener);
  web.window.addEventListener('pagehide', ((web.Event _) => save()).toJS);
}
