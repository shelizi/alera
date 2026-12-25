import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_actions.dart';
import 'package:flutter_test/flutter_test.dart';

final _token = 'a' * 64;

class _FakeClient extends Fake implements MobileRuntimeClient {
  final calls = <String>[];

  @override
  bool supportsWorkspaceCrossVolumeTrash = false;

  @override
  Future<MobileWorkspaceTextSaveResult> createWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String text,
  }) async {
    calls.add('create $relativePath "$text"');
    return .new(relativePath: relativePath, sha256: _token, sizeBytes: 0);
  }

  @override
  Future<MobileWorkspaceDirectoryRelocationReview>
  selectWorkspaceDirectoryRelocation({
    required String workspaceId,
    required String relativePath,
  }) async => .new(
    workspaceId: workspaceId,
    relativePath: relativePath,
    destination: '',
    entryCount: 1,
    token: _token,
  );

  @override
  Future<MobileWorkspaceDirectoryRelocationReview>
  reviewWorkspaceDirectoryRelocation({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  }) async => .new(
    workspaceId: source.workspaceId,
    relativePath: source.relativePath,
    destination: '[$destinationDirectory] $newName',
    entryCount: 1,
    token: _token,
  );

  @override
  Future<String> relocateWorkspaceDirectory(
    MobileWorkspaceDirectoryRelocationReview review,
  ) async => review.destination;

  @override
  Future<MobileWorkspaceTrashEntry> moveWorkspaceNativeToTrash(
    MobileWorkspaceNativeTrashReview review, {
    bool allowCrossVolume = false,
  }) async {
    calls.add('trash $allowCrossVolume');
    return _item('id', 0);
  }

  @override
  Future<MobileWorkspaceTrashList> listWorkspaceNativeTrash(
    String workspaceId,
  ) async => .new(
    items: [_item('old', 1), _item('new', 2)],
    limit: 64,
    capacityBytes: 0,
  );
}

MobileWorkspaceTrashEntry _item(String id, int deletedAtMs) => .new(
  id: id,
  relativePath: id,
  sha256: _token,
  sizeBytes: 0,
  deletedAtMs: deletedAtMs,
);

MobileWorkspaceDirectoryEntry _folder(String path) => .new(
  name: path.split('/').last,
  relativePath: path,
  isDirectory: true,
  sizeBytes: 0,
);

void main() {
  late _FakeClient client;
  late WorkspaceFileActions actions;
  setUp(() {
    client = _FakeClient();
    actions = .new(client: client, workspaceId: 'workspace');
  });

  test('a new file is empty and inside the chosen folder', () async {
    await actions.createFile('', 'a');
    await actions.createFile('lib/src', 'b');
    expect(client.calls, ['create a ""', 'create lib/src/b ""']);
  });

  test('a renamed folder stays where it is', () async {
    expect(await actions.rename(_folder('lib'), 'src'), '[] src');
    expect(await actions.rename(_folder('a/b/c'), 'd'), '[a/b] d');
  });

  test('another drive is used only when the Host can do that', () async {
    final review = MobileWorkspaceNativeTrashReview(
      workspaceId: 'workspace',
      relativePath: 'a',
      isDirectory: false,
      entryCount: 1,
      sizeBytes: 0,
      sha256: _token,
      token: _token,
    );
    await actions.delete(review);
    client.supportsWorkspaceCrossVolumeTrash = true;
    await actions.delete(review);
    expect(client.calls, ['trash false', 'trash true']);
  });

  test('deleted files are listed newest first', () async {
    expect(
      [for (final item in await actions.deleted()) item.id],
      ['new', 'old'],
    );
  });
}
