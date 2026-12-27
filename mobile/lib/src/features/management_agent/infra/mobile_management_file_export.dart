import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:path/path.dart' as p;
import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';

/// Offers a file of a chat to the other apps of the phone. In a browser it is
/// downloaded.
Future<void> exportManagementFile(String name, Uint8List bytes) =>
    shareManagementFile(name, bytes);

@visibleForTesting
Future<void> shareManagementFile(
  String name,
  Uint8List bytes, {
  Future<Directory> Function() temporaryDirectory = getTemporaryDirectory,
  Future<Object?> Function(ShareParams params)? share,
}) async {
  final safe = managementExportName(name);
  if (kIsWeb) {
    await XFile.fromData(bytes, name: safe).saveTo(safe);
    return;
  }
  final directory = await (await temporaryDirectory()).createTemp(
    'alera-chat-file-',
  );
  try {
    final file = File(p.join(directory.path, safe));
    await file.writeAsBytes(bytes, flush: true);
    await (share ?? SharePlus.instance.share)(
      ShareParams(
        files: [XFile(file.path)],
        // An iPad refuses to share without a place to point at.
        sharePositionOrigin: _middle(),
      ),
    );
  } finally {
    try {
      await directory.delete(recursive: true);
    } on FileSystemException {
      // The phone clears this folder itself.
    }
  }
}

Rect? _middle() {
  final view = WidgetsBinding.instance.platformDispatcher.views.firstOrNull;
  if (view == null) return null;
  final size = view.physicalSize / view.devicePixelRatio;
  return Rect.fromCenter(center: size.center(Offset.zero), width: 1, height: 1);
}

/// The [name] an Agent or another computer gave, as one plain file name.
String managementExportName(String name) {
  final safe = name
      .split(RegExp(r'[\\/]'))
      .last
      // Marks that turn the direction of text can hide the real ending.
      .replaceAll(
        RegExp(
          '[\u0000-\u001f\u007f-\u009f\u200e\u200f\u202a-\u202e\u2066-\u2069]',
        ),
        '',
      )
      .replaceAll(RegExp('[<>:"|?*]'), '_')
      .replaceFirst(RegExp(r'^[\s.]+'), '')
      .replaceFirst(RegExp(r'[\s.]+$'), '');
  if (safe.isEmpty) return 'file';
  // File systems count bytes, and the ending decides which app opens it.
  const longest = 200;
  if (utf8.encode(safe).length <= longest) return safe;
  final ending = p.extension(safe);
  final kept = utf8.encode(ending).length <= 20 ? ending : '';
  final stem = safe.substring(0, safe.length - kept.length).runes.toList();
  while (utf8.encode(String.fromCharCodes(stem)).length >
      longest - utf8.encode(kept).length) {
    stem.removeLast();
  }
  return '${String.fromCharCodes(stem)}$kept';
}
