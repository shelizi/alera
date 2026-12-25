import 'dart:js_interop';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:web/web.dart' as web;

typedef _Receiver = ({
  bool Function() acceptsPaste,
  void Function(String text) onText,
  void Function(List<LocalFile> files) onFiles,
});

class BrowserTerminalTransfer implements TerminalTransfer {
  /// Listens for as long as the page lives: a file dropped where nothing takes
  /// it would otherwise replace the page.
  BrowserTerminalTransfer() {
    web.window
      ..addEventListener('dragover', _dragOver.toJS)
      ..addEventListener('drop', _drop.toJS)
      // Captured before Flutter's own input element sees it.
      ..addEventListener('paste', _paste.toJS, true.toJS);
  }

  _Receiver? _receiver;

  @override
  void Function() receive({
    required bool Function() acceptsPaste,
    required void Function(String text) onText,
    required void Function(List<LocalFile> files) onFiles,
  }) {
    final receiver = _receiver = (
      acceptsPaste: acceptsPaste,
      onText: onText,
      onFiles: onFiles,
    );
    return () {
      // The next terminal may already have taken over.
      if (identical(_receiver, receiver)) _receiver = null;
    };
  }

  @override
  void pick() {
    final input = web.HTMLInputElement()
      ..type = 'file'
      ..multiple = true;
    input.addEventListener(
      'change',
      ((web.Event _) => _deliver(input.files)).toJS,
    );
    input.click();
  }

  void _dragOver(web.DragEvent event) => event.preventDefault();

  void _drop(web.DragEvent event) {
    event.preventDefault();
    _deliver(event.dataTransfer?.files);
  }

  void _paste(web.ClipboardEvent event) {
    final receiver = _receiver;
    final data = event.clipboardData;
    if (receiver == null || data == null || !receiver.acceptsPaste()) return;
    event
      ..preventDefault()
      ..stopImmediatePropagation();
    // Copied text, as from a spreadsheet, can come with a picture of itself.
    final text = data.getData('text/plain');
    text.isEmpty ? _deliver(data.files) : receiver.onText(text);
  }

  void _deliver(web.FileList? files) {
    if (files == null || files.length == 0) return;
    _receiver?.onFiles([
      for (var index = 0; index < files.length; index++)
        _BrowserFile(files.item(index)!),
    ]);
  }
}

class _BrowserFile(final web.File _file) implements LocalFile {
  @override
  String get name => _file.name;

  @override
  int get size => _file.size;

  @override
  Stream<List<int>> read() async* {
    for (var start = 0; start < size; start += maxPromptFileChunkBytes) {
      final end = start + maxPromptFileChunkBytes;
      final part = await _file
          .slice(start, end < size ? end : size)
          .arrayBuffer()
          .toDart;
      yield part.toDart.asUint8List();
    }
  }
}
