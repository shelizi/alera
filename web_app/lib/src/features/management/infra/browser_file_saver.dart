import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

/// Downloads [bytes]. They are never opened by the page itself, whatever kind
/// of file they claim to be.
void downloadInBrowser(String name, Uint8List bytes) {
  final url = web.URL.createObjectURL(
    web.Blob(
      [bytes.toJS].toJS,
      web.BlobPropertyBag(type: 'application/octet-stream'),
    ),
  );
  web.HTMLAnchorElement()
    ..href = url
    ..download = name
    ..click();
  // Some browsers read it only after the click.
  Timer(const Duration(minutes: 1), () => web.URL.revokeObjectURL(url));
}
