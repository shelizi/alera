import 'dart:js_interop';

import 'package:web/web.dart' as web;

final _ask = ((web.BeforeUnloadEvent event) => event.preventDefault()).toJS;

/// Lets the browser ask before a reload or close loses unsaved edits.
void guardUnload({required bool unsaved}) {
  if (unsaved) {
    web.window.addEventListener('beforeunload', _ask);
  } else {
    web.window.removeEventListener('beforeunload', _ask);
  }
}
