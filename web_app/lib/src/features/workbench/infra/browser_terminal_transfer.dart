import 'dart:async';
import 'dart:js_interop';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:web/web.dart' as web;

typedef _Receiver = ({
  bool Function() isCurrent,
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

  /// One for every terminal on screen.
  final _receivers = <_Receiver>[];

  _Receiver? get _receiver =>
      _receivers.where((receiver) => receiver.isCurrent()).firstOrNull ??
      _receivers.lastOrNull;

  @override
  void Function() receive({
    required bool Function() isCurrent,
    required bool Function() acceptsPaste,
    required void Function(String text) onText,
    required void Function(List<LocalFile> files) onFiles,
  }) {
    final receiver = (
      isCurrent: isCurrent,
      acceptsPaste: acceptsPaste,
      onText: onText,
      onFiles: onFiles,
    );
    _receivers.add(receiver);
    return () => _receivers.remove(receiver);
  }

  @override
  void pick() => unawaited(
    choose().then((files) {
      if (files.isNotEmpty) _receiver?.onFiles(files);
    }),
  );

  @override
  Future<List<LocalFile>> choose() {
    final chosen = Completer<List<LocalFile>>();
    final input = web.HTMLInputElement()
      ..type = 'file'
      ..multiple = true;
    void done(web.Event _) {
      if (!chosen.isCompleted) chosen.complete(_files(input.files));
    }

    input
      ..addEventListener('change', done.toJS)
      ..addEventListener('cancel', done.toJS)
      ..click();
    return chosen.future;
  }

  void _dragOver(web.DragEvent event) => event.preventDefault();

  void _drop(web.DragEvent event) {
    event.preventDefault();
    _deliver(event.dataTransfer?.files);
  }

  void _paste(web.ClipboardEvent event) {
    final receiver = _receivers
        .where((receiver) => receiver.acceptsPaste())
        .firstOrNull;
    final data = event.clipboardData;
    if (receiver == null || data == null) return;
    event
      ..preventDefault()
      ..stopImmediatePropagation();
    // Copied text, as from a spreadsheet, can come with a picture of itself.
    final text = data.getData('text/plain');
    text.isEmpty ? receiver.onFiles(_files(data.files)) : receiver.onText(text);
  }

  void _deliver(web.FileList? list) {
    final files = _files(list);
    if (files.isNotEmpty) _receiver?.onFiles(files);
  }

  static List<LocalFile> _files(web.FileList? files) => [
    if (files != null)
      for (var index = 0; index < files.length; index++)
        _BrowserFile(files.item(index)!),
  ];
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
