import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_directory_batch.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_directory_clipboard.dart';
import 'package:flutter_test/flutter_test.dart';

MobileWorkspaceDirectoryEntry _file(String path) =>
    MobileWorkspaceDirectoryEntry(
      name: path.split('/').last,
      relativePath: path,
      isDirectory: false,
      sizeBytes: 5,
    );

MobileWorkspaceDirectoryEntry _folder(String path) =>
    MobileWorkspaceDirectoryEntry(
      name: path.split('/').last,
      relativePath: path,
      isDirectory: true,
      sizeBytes: 0,
    );

/// Only what a batch asks for. Anything else throws.
class _Client implements MobileRuntimeClient {
  final calls = <String>[];
  bool copyFolders = true;
  bool copyFiles = true;
  String reviewedWorkspace = 'ws';
  String? receipt;

  @override
  bool get supportsWorkspaceDirectoryCopy => copyFolders;
  @override
  bool get supportsWorkspaceDirectoryRelocate => true;
  @override
  bool get supportsWorkspaceRegularCopy => copyFiles;
  @override
  bool get supportsWorkspaceRegularMove => true;
  @override
  bool get supportsWorkspaceRegularRename => true;
  @override
  bool get supportsWorkspaceNativeTrash => true;

  @override
  Future<MobileWorkspaceDirectoryRelocationReview>
  selectWorkspaceDirectoryCopy({
    required String workspaceId,
    required String relativePath,
  }) async {
    calls.add('select:$relativePath');
    return MobileWorkspaceDirectoryRelocationReview(
      workspaceId: workspaceId,
      relativePath: relativePath,
      destination: '',
      entryCount: 2,
      token: 'a' * 64,
      totalBytes: 10,
    );
  }

  @override
  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularCopy({
    required String workspaceId,
    required String relativePath,
  }) async {
    calls.add('select:$relativePath');
    return MobileWorkspaceRegularMoveSource(
      workspaceId: workspaceId,
      relativePath: relativePath,
      sizeBytes: 5,
      token: 'a' * 64,
    );
  }

  @override
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularCopy({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
    required String newName,
  }) async {
    calls.add('review:${source.relativePath}');
    return MobileWorkspaceRegularRenameReview(
      workspaceId: reviewedWorkspace,
      relativePath: source.relativePath,
      destination: '$destinationDirectory/$newName',
      sizeBytes: 5,
      token: 'b' * 64,
    );
  }

  @override
  Future<String> copyWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  ) async {
    calls.add('copy:${review.destination}');
    return receipt ?? review.destination;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

WorkspaceFileCopyClipboard _copied(_Client client, String path) =>
    WorkspaceFileCopyClipboard(
      client,
      MobileWorkspaceRegularMoveSource(
        workspaceId: 'ws',
        relativePath: path,
        sizeBytes: 5,
        token: 'a' * 64,
      ),
    );

WorkspaceFolderClipboard _folderClip(
  _Client client,
  String path, {
  required bool cut,
}) => WorkspaceFolderClipboard(
  client,
  MobileWorkspaceDirectoryRelocationReview(
    workspaceId: 'ws',
    relativePath: path,
    destination: '',
    entryCount: 2,
    token: 'a' * 64,
    totalBytes: 10,
  ),
  cut: cut,
);

void main() {
  group('running a batch', () {
    late List<String> events;
    late bool current;
    late WorkspaceDirectoryBatch batch;

    setUp(() {
      events = [];
      current = true;
      batch = WorkspaceDirectoryBatch(isCurrent: () => current);
    });

    WorkspaceBatchStep step(String name, {void Function()? onWrite}) =>
        () async {
          events.add('review $name');
          return WorkspaceBatchItem(
            source: name,
            destination: 'target/$name',
            details: '',
            detailValues: const {},
            execute: () async {
              events.add('write $name');
              onWrite?.call();
            },
          );
        };

    Future<void> run() => batch.run(
      onUnconfirmed: (item, error, trace) => events.add('lost ${item.source}'),
    );

    List<WorkspaceBatchItemState> states() => [
      for (var i = 0; i < batch.items.length; i++) batch.stateOf(i),
    ];

    test('reviews everything, then writes in order', () async {
      await batch.review([step('a'), step('b')]);
      expect(events, ['review a', 'review b']);
      expect(batch.notAttempted, 2);

      expect(batch.approve(), isTrue);
      await run();
      expect(events.skip(2), ['write a', 'write b']);
      expect(batch.confirmed, 2);
      expect(batch.notAttempted, 0);
      expect(batch.hasUnconfirmed, isFalse);
    });

    test('writes nothing without approval', () async {
      await batch.review([step('a')]);

      await expectLater(run(), throwsStateError);
      expect(events, ['review a']);
    });

    test('cannot be approved after the shown place changed', () async {
      await batch.review([step('a')]);
      current = false;

      expect(batch.approve(), isFalse);
      expect(batch.approved, isFalse);
      await expectLater(run(), throwsStateError);
      expect(events, ['review a']);
    });

    test('cannot be approved without items', () async {
      await batch.review(const []);
      expect(batch.approve(), isFalse);
    });

    test('checks the shown place before the first write', () async {
      await batch.review([step('a')]);
      expect(batch.approve(), isTrue);
      current = false;

      await run();
      expect(events, ['review a']);
      expect(batch.notAttempted, 1);
    });

    test('checks the shown place again before each later write', () async {
      await batch.review([
        step('a', onWrite: () => current = false),
        step('b'),
      ]);
      expect(batch.approve(), isTrue);

      await run();
      expect(events, ['review a', 'review b', 'write a']);
      expect(states(), [
        WorkspaceBatchItemState.completed,
        WorkspaceBatchItemState.notAttempted,
      ]);
    });

    test('stops at an unconfirmed item and never repeats it', () async {
      await batch.review([
        step('a'),
        step('b', onWrite: () => throw StateError('No answer')),
        step('c'),
      ]);
      expect(batch.approve(), isTrue);

      await run();
      expect(events.skip(3), ['write a', 'write b', 'lost b']);
      expect(states(), [
        WorkspaceBatchItemState.completed,
        WorkspaceBatchItemState.unconfirmed,
        WorkspaceBatchItemState.notAttempted,
      ]);
      expect(batch.confirmed, 1);
      expect(batch.hasUnconfirmed, isTrue);
      expect(batch.notAttempted, 1);
    });

    test('a review that lost its place leaves no items', () async {
      final leaving = [
        step('a'),
        () async {
          final item = await step('b')();
          current = false;
          return item;
        },
        step('c'),
      ];

      await expectLater(batch.review(leaving), throwsStateError);
      expect(events, ['review a', 'review b']);
      expect(batch.items, isEmpty);
    });
  });

  group('picking the sources', () {
    test('reviews files and folders for one clipboard', () async {
      final client = _Client();
      final reviewing = <String>[];
      final clipboard = await selectWorkspaceBatchClipboard(
        client: client,
        workspaceId: 'ws',
        entries: [_folder('assets'), _file('a.bin')],
        cut: false,
        isCurrent: () => true,
        onReviewing: reviewing.add,
      );

      expect(clipboard!.source, same(client));
      expect(clipboard.entries.map((entry) => entry.relativePath), [
        'assets',
        'a.bin',
      ]);
      expect(reviewing, ['assets', 'a.bin']);
    });

    test('ends without a clipboard when the shown place changed', () async {
      final client = _Client();
      final clipboard = await selectWorkspaceBatchClipboard(
        client: client,
        workspaceId: 'ws',
        entries: [_file('a.bin'), _file('b.bin')],
        cut: false,
        isCurrent: () => client.calls.isEmpty,
      );

      expect(clipboard, isNull);
      expect(client.calls, ['select:a.bin']);
    });

    test('refuses an item the Host cannot copy', () async {
      final client = _Client()..copyFiles = false;
      await expectLater(
        selectWorkspaceBatchSource(client, 'ws', _file('a.bin'), cut: false),
        throwsStateError,
      );
      expect(client.calls, isEmpty);
    });
  });

  group('planning the destinations', () {
    List<String> plan(
      WorkspaceBatchClipboard clipboard,
      String directory,
      Set<String> existing,
    ) => [
      for (final (_, path) in planWorkspaceBatchDestinations(
        clipboard,
        directory,
        existing,
      ))
        path,
    ];

    test('keeps names in another folder and refuses an existing one', () {
      final client = _Client();
      final clipboard = WorkspaceBatchClipboard(client, [
        _copied(client, 'a.txt'),
        _folderClip(client, 'assets', cut: false),
      ], cut: false);

      expect(plan(clipboard, 'target', {}), ['target/a.txt', 'target/assets']);
      expect(
        () => plan(clipboard, 'target', {'target/A.txt'}),
        throwsStateError,
      );
    });

    test('finds a free copy name in the same folder', () {
      final client = _Client();
      final clipboard = WorkspaceBatchClipboard(client, [
        _copied(client, 'a.txt'),
        _folderClip(client, 'assets', cut: false),
      ], cut: false);

      expect(plan(clipboard, '', {'a.txt', 'assets', 'a copy.txt'}), [
        'a copy 2.txt',
        'assets copy',
      ]);
    });

    test('never puts a folder into itself', () {
      final client = _Client();
      final clipboard = WorkspaceBatchClipboard(client, [
        _folderClip(client, 'assets', cut: true),
      ], cut: true);

      expect(clipboard.canPasteInto('assets/icons'), isFalse);
      expect(() => plan(clipboard, 'assets/icons', {}), throwsArgumentError);
    });
  });

  group('writing one item', () {
    Future<WorkspaceBatchItem> prepare(_Client client) =>
        prepareWorkspaceBatchDestination(
          'ws',
          _copied(client, 'a.txt'),
          'target',
          'a.txt',
          'target/a.txt',
        );

    test('refuses a review of another workspace', () async {
      final client = _Client()..reviewedWorkspace = 'other';
      await expectLater(prepare(client), throwsStateError);
      expect(client.calls, ['review:a.txt']);
    });

    test('confirms only the reviewed destination', () async {
      final client = _Client();
      final item = await prepare(client);
      expect(client.calls, ['review:a.txt']);
      await item.execute();
      expect(client.calls.last, 'copy:target/a.txt');

      client.receipt = 'target/other.txt';
      await expectLater(item.execute(), throwsStateError);
    });
  });

  test('support depends on the kind and size of the item', () {
    final client = _Client()..copyFolders = false;
    bool copy(MobileWorkspaceDirectoryEntry entry) =>
        workspaceBatchSupports(client, entry, WorkspaceBatchAction.copy);
    expect(copy(_file('a.bin')), isTrue);
    expect(copy(_folder('assets')), isFalse);
    expect(
      copy(
        const MobileWorkspaceDirectoryEntry(
          name: 'big.bin',
          relativePath: 'big.bin',
          isDirectory: false,
          sizeBytes: maxMobileWorkspaceRegularRenameBytes + 1,
        ),
      ),
      isFalse,
    );
  });

  test('a batch can be pasted only where every item can', () {
    final client = _Client();
    final clipboard = WorkspaceBatchClipboard(client, [
      _folderClip(client, 'assets', cut: true),
      _folderClip(client, 'src/icons', cut: true),
    ], cut: true);

    expect(clipboard.canPasteInto('target'), isTrue);
    expect(clipboard.canPasteInto(''), isFalse);
    expect(clipboard.canPasteInto('src'), isFalse);
    expect(clipboard.relativePath, 'assets');
  });
}
