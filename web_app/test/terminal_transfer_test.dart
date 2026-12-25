import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:flutter_test/flutter_test.dart';

class _File(@override final String name, @override final int size)
    implements LocalFile {
  @override
  Stream<List<int>> read() => const Stream.empty();
}

class _FakeClient extends Fake implements MobileCodexWorkspaceClient {
  final uploaded = <String>[];

  @override
  Future<PromptFileUploadResult> uploadPromptFile({
    required String name,
    required int sizeBytes,
    required Stream<List<int>> Function() openRead,
  }) async {
    uploaded.add(name);
    return .new(hostPath: '/uploads/$name');
  }
}

void main() {
  test('names every upload and quotes a path with spaces', () async {
    expect(
      await uploadForPrompt(_FakeClient(), [
        _File('a.png', 1),
        _File('b c', 1),
      ]),
      '/uploads/a.png "/uploads/b c" ',
    );
  });

  test('uploads nothing when one file cannot be sent', () async {
    final client = _FakeClient();
    for (final size in [0, maxPromptFileBytes + 1]) {
      await expectLater(
        uploadForPrompt(client, [_File('a', 1), _File('b', size)]),
        throwsStateError,
      );
    }
    expect(client.uploaded, isEmpty);
  });
}
