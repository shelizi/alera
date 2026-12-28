import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workspace_blame.g.dart';

/// Who last changed each line of the saved file. The Host answers a few lines
/// at a time, so more of them follow.
@Riverpod(retry: neverRetry)
Stream<MobileGitBlamePage> workspaceBlame(
  Ref ref,
  String runtimeId,
  String workspaceId,
  String path,
) async* {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  Future<MobileGitBlamePage> read([MobileGitBlameCursor? cursor]) =>
      client.loadWorkspaceGitBlame(
        workspaceId,
        relativePath: path,
        version: .saved,
        cursor: cursor,
      );
  var blame = await read();
  yield blame;
  while (blame.nextCursor != null && ref.mounted) {
    blame = blame.append(await read(blame.nextCursor));
    yield blame;
  }
}
