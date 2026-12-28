import 'dart:typed_data';

import 'package:alera_management/alera_management.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';

/// Lets the user choose files of this computer for a chat.
Future<List<ManagementAttachment>> pickManagementFiles(
  TerminalTransfer transfer,
) async {
  return readManagementFiles(await transfer.choose());
}

Future<List<ManagementAttachment>> readManagementFiles(
  List<LocalFile> files,
) async {
  // Checked before reading, so a large video never fills the memory.
  if (files.any((file) => file.size > ManagementAgentClient.maxUpload)) {
    throw const ManagementAttachmentTooLarge();
  }
  return [for (final file in files) .upload(file.name, await _bytes(file))];
}

Future<Uint8List> _bytes(LocalFile file) async {
  final bytes = BytesBuilder(copy: false);
  await file.read().forEach(bytes.add);
  return bytes.takeBytes();
}
