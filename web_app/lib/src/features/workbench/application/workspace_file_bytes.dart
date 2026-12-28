import 'dart:typed_data';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_file_bytes.g.dart';

/// The largest file that is kept in the page to show it.
const maxShownFileBytes = 32 * 1024 * 1024;

/// A whole file that is not text. The Host sends it in parts.
@Riverpod(retry: neverRetry)
Future<Uint8List> workspaceFileBytes(
  Ref ref,
  String runtimeId,
  String workspaceId,
  String path,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  Future<MobileWorkspaceFileRange> read(int offset) => client.readWorkspaceFile(
    workspaceId: workspaceId,
    relativePath: path,
    offset: offset,
  );
  final bytes = BytesBuilder(copy: false);
  var part = await read(0);
  final total = part.totalBytes;
  if (total > maxShownFileBytes) {
    throw StateError('This file is too large to show here.');
  }
  bytes.add(part.bytes);
  while (bytes.length < total && ref.mounted) {
    part = await read(part.nextOffset);
    if (part.totalBytes != total || part.bytes.isEmpty) {
      throw StateError('This file changed while it was read. Try again.');
    }
    bytes.add(part.bytes);
  }
  return bytes.takeBytes();
}
