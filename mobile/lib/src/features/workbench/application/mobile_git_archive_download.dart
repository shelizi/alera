import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_git_archive.dart';
import 'package:crypto/crypto.dart';

/// Stream each bounded response directly to a private device file. A failed,
/// cancelled or corrupted transfer never leaves a shareable partial file.
Future<void> downloadMobileGitArchive({
  required MobileGitArchiveReceipt receipt,
  required File output,
  required Future<Uint8List> Function(int offset) read,
  required bool Function() cancelled,
  required void Function(int bytes) onProgress,
}) async {
  try {
    final file = await output.open(mode: FileMode.write);
    try {
      var offset = 0;
      while (offset < receipt.totalBytes) {
        if (cancelled()) throw const MobileGitArchiveCancelled();
        final bytes = await read(offset);
        if (cancelled()) throw const MobileGitArchiveCancelled();
        final expected = (receipt.totalBytes - offset).clamp(
          0,
          maxMobileGitArchiveChunkBytes,
        );
        if (bytes.length != expected) {
          throw const FormatException('Invalid Git archive chunk size');
        }
        await file.writeFrom(bytes);
        offset += bytes.length;
        onProgress(offset);
      }
      await file.flush();
    } finally {
      await file.close();
    }
    final digest = await sha256.bind(output.openRead()).first;
    if (cancelled()) throw const MobileGitArchiveCancelled();
    if (digest.toString() != receipt.sha256 ||
        await output.length() != receipt.totalBytes) {
      throw const FormatException('Git archive checksum mismatch');
    }
  } on Object {
    if (await output.exists()) await output.delete();
    rethrow;
  }
}

class MobileGitArchiveCancelled implements Exception {
  const MobileGitArchiveCancelled();
}
