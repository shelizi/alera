import 'dart:typed_data';

import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'file_saver.g.dart';

/// Saves a file on the computer that runs the browser.
typedef FileSaver = void Function(String name, Uint8List bytes);

/// `main` supplies the browser's, which only compiles for the web.
@Riverpod(keepAlive: true)
FileSaver fileSaver(Ref ref) =>
    throw UnimplementedError('Override fileSaverProvider.');
