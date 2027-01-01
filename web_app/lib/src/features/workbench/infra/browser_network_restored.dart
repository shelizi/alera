import 'dart:async';
import 'dart:js_interop';

import 'package:web/web.dart' as web;

/// The browser's `online` event, for as long as somebody listens.
Stream<void> networkRestored() {
  late final StreamController<void> restored;
  final listener = ((web.Event _) => restored.add(null)).toJS;
  restored = StreamController<void>.broadcast(
    onListen: () => web.window.addEventListener('online', listener),
    onCancel: () => web.window.removeEventListener('online', listener),
  );
  return restored.stream;
}
