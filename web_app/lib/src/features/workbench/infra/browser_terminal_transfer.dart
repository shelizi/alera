import 'dart:async';
import 'dart:js_interop';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:web/web.dart' as web;

typedef _Receiver = ({
  bool Function() isCurrent,
  bool Function() acceptsPaste,
  void Function(String text)? onText,
  void Function(List<LocalFile> files) onFiles,
  void Function(bool over)? onHover,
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

  _Receiver? get _current =>
      _receivers.where((receiver) => receiver.isCurrent()).firstOrNull;

  _Receiver? _hovered;
  Timer? _left;

  @override
  void Function() receive({
    required bool Function() isCurrent,
    required bool Function() acceptsPaste,
    void Function(String text)? onText,
    required void Function(List<LocalFile> files) onFiles,
    void Function(bool over)? onHover,
  }) {
    final receiver = (
      isCurrent: isCurrent,
      acceptsPaste: acceptsPaste,
      onText: onText,
      onFiles: onFiles,
      onHover: onHover,
    );
    _receivers.add(receiver);
    return () {
      _receivers.remove(receiver);
      if (identical(_hovered, receiver)) _hovered = null;
    };
  }

  @override
  void pick() => unawaited(
    choose().then((files) {
      if (files.isEmpty) return;
      (_current ?? _receivers.lastOrNull)?.onFiles(files);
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

  void _dragOver(web.DragEvent event) {
    event.preventDefault();
    final types = event.dataTransfer?.types.toDart ?? const [];
    if (types.any((type) => type.toDart == 'Files')) _hover(_current);
  }

  /// Leaving the page has no event of its own that is reliable, but the browser
  /// repeats the last one at least every 350 ms while files are above it.
  void _hover(_Receiver? receiver) {
    _left?.cancel();
    if (receiver != null) {
      _left = Timer(const Duration(milliseconds: 600), () => _hover(null));
    }
    if (identical(receiver, _hovered)) return;
    _hovered?.onHover?.call(false);
    _hovered = receiver;
    receiver?.onHover?.call(true);
  }

  void _drop(web.DragEvent event) {
    event.preventDefault();
    _hover(null);
    final files = _files(event.dataTransfer?.files);
    // Nothing hidden behind another page may take them.
    if (files.isNotEmpty) _current?.onFiles(files);
  }

  void _paste(web.ClipboardEvent event) {
    final receiver = _receivers
        .where((receiver) => receiver.acceptsPaste())
        .firstOrNull;
    final data = event.clipboardData;
    if (receiver == null || data == null) return;
    // Copied text, as from a spreadsheet, can come with a picture of itself.
    final text = data.getData('text/plain');
    final files = text.isEmpty ? _files(data.files) : const <LocalFile>[];
    if (receiver.onText == null && files.isEmpty) return;
    event
      ..preventDefault()
      ..stopImmediatePropagation();
    text.isEmpty ? receiver.onFiles(files) : receiver.onText!(text);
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
