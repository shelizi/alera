import 'dart:convert';
import 'dart:typed_data';

const mobileWorkspaceGitTagHistoryCapability = 'mobileWorkspaceGitTagHistoryV1';
const mobileWorkspaceGitArchiveCapability = 'mobileWorkspaceGitArchiveV1';
const maxMobileGitArchiveBytes = 64 * 1024 * 1024;
const maxMobileGitArchiveChunkBytes = 256 * 1024;

enum MobileGitArchiveFormat { zip, tar }

class MobileGitArchiveReceipt {
  MobileGitArchiveReceipt.fromJson(Map<String, Object?> json)
    : workspaceId = json['workspaceId'] as String,
      archiveId = json['archiveId'] as String,
      targetOid = json['targetOid'] as String,
      format = MobileGitArchiveFormat.values.byName(json['format'] as String),
      fileName = json['fileName'] as String,
      totalBytes = json['totalBytes'] as int,
      sha256 = json['sha256'] as String {
    if (workspaceId.isEmpty ||
        !RegExp(r'^[0-9a-f]{32}$').hasMatch(archiveId) ||
        !RegExp(r'^[0-9a-f]{40}$').hasMatch(targetOid) ||
        totalBytes <= 0 ||
        totalBytes > maxMobileGitArchiveBytes ||
        !RegExp(r'^[0-9a-f]{64}$').hasMatch(sha256) ||
        fileName != 'git-${targetOid.substring(0, 12)}.${format.name}') {
      throw const FormatException('Invalid Git archive receipt');
    }
  }
  final String workspaceId;
  final String archiveId;
  final String targetOid;
  final MobileGitArchiveFormat format;
  final String fileName;
  final int totalBytes;
  final String sha256;
}

Uint8List decodeMobileGitArchiveChunk(
  MobileGitArchiveReceipt receipt,
  int offset,
  int length,
  Map<String, Object?> json,
) {
  if (offset < 0 ||
      offset >= receipt.totalBytes ||
      length <= 0 ||
      length > maxMobileGitArchiveChunkBytes) {
    throw const FormatException('Invalid archive read range');
  }
  final expected = (receipt.totalBytes - offset).clamp(0, length);
  final encoded = json['dataBase64'];
  if (json['archiveId'] != receipt.archiveId ||
      json['offset'] != offset ||
      json['totalBytes'] != receipt.totalBytes ||
      json['nextOffset'] != offset + expected ||
      encoded is! String ||
      encoded.length != ((expected + 2) ~/ 3) * 4) {
    throw const FormatException('Git archive range identity changed');
  }
  final bytes = base64Decode(encoded);
  if (bytes.length != expected) {
    throw const FormatException('Invalid archive chunk length');
  }
  return bytes;
}
