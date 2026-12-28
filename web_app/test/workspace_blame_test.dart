import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_blame.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

final _digest = 'c' * 64;

class _Client extends Fake implements MobileRuntimeClient {
  @override
  Future<MobileGitBlamePage> loadWorkspaceGitBlame(
    String workspaceId, {
    required String relativePath,
    required MobileGitBlameVersion version,
    MobileGitBlameCursor? cursor,
  }) async {
    final at = cursor?.offset ?? 0;
    return .new(
      workspaceId: workspaceId,
      instanceId: 'instance',
      relativePath: relativePath,
      version: version,
      headOid: 'a' * 40,
      snapshotSha256: _digest,
      totalLines: 3,
      lines: [.new(line: at + 1, text: 'line ${at + 1}', textTruncated: false)],
      nextCursor: at == 2 ? null : .new(offset: at + 1, fingerprint: _digest),
    );
  }
}

void main() {
  test('all lines arrive, although the Host sends a few at a time', () async {
    final container = ProviderContainer(
      overrides: [
        hostConnectionProvider.overrideWithBuild((_, _) async => _Client()),
      ],
    );
    addTearDown(container.dispose);
    final blame = workspaceBlameProvider('host', 'workspace', 'a.txt');
    final seen = <int>[];
    container.listen(blame, (_, page) => seen.add(page.value!.lines.length));
    await container.read(blame.future);
    await pumpEventQueue();
    expect(seen, [1, 2, 3]);
    expect(container.read(blame).value!.nextCursor, isNull);
  });
}
