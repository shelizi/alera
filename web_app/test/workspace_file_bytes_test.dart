import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_bytes.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client extends Fake implements MobileRuntimeClient {
  int total = 5;
  bool changes = false;

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    final end = (offset + 2).clamp(0, total);
    return .new(
      relativePath: relativePath,
      offset: offset,
      nextOffset: end,
      totalBytes: changes && offset > 0 ? total + 1 : total,
      mimeType: 'application/pdf',
      isText: false,
      bytes: [for (var at = offset; at < end; at++) at],
    );
  }
}

void main() {
  late _Client client;
  late ProviderContainer container;
  setUp(() {
    client = _Client();
    container = ProviderContainer(
      overrides: [
        hostConnectionProvider.overrideWithBuild((_, _) async => client),
      ],
    );
    addTearDown(container.dispose);
  });
  Future<List<int>> read() {
    final file = workspaceFileBytesProvider('host', 'workspace', 'a.pdf');
    container.listen(file, (_, _) {});
    return container.read(file.future);
  }

  test('the parts of a file are put together', () async {
    expect(await read(), [0, 1, 2, 3, 4]);
  });

  test('a file that changes while it is read is not shown', () async {
    client.changes = true;
    await expectLater(read(), throwsStateError);
  });

  test('a file that is too large is not read', () async {
    client.total = maxShownFileBytes + 1;
    await expectLater(read(), throwsStateError);
  });
}
