import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_duplicate.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_directory_clipboard.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_directory_rename_plan.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_directory_selection.dart';

enum WorkspaceBatchAction { copy, move, rename, recovery }

String workspaceBatchLabel(WorkspaceBatchAction action) => switch (action) {
  WorkspaceBatchAction.copy => 'Copy',
  WorkspaceBatchAction.move => 'Move',
  WorkspaceBatchAction.rename => 'Rename',
  WorkspaceBatchAction.recovery => 'Move to recovery',
};

bool workspaceBatchSupports(
  MobileRuntimeClient client,
  MobileWorkspaceDirectoryEntry entry,
  WorkspaceBatchAction action,
) {
  if (!entry.isDirectory &&
      (entry.sizeBytes < 0 ||
          entry.sizeBytes > maxMobileWorkspaceRegularRenameBytes)) {
    return false;
  }
  return switch (action) {
    WorkspaceBatchAction.copy =>
      entry.isDirectory
          ? client.supportsWorkspaceDirectoryCopy
          : client.supportsWorkspaceRegularCopy,
    WorkspaceBatchAction.move =>
      entry.isDirectory
          ? client.supportsWorkspaceDirectoryRelocate
          : client.supportsWorkspaceRegularMove,
    WorkspaceBatchAction.rename =>
      entry.isDirectory
          ? client.supportsWorkspaceDirectoryRelocate
          : client.supportsWorkspaceRegularRename,
    WorkspaceBatchAction.recovery => client.supportsWorkspaceNativeTrash,
  };
}

class WorkspaceBatchItem {
  const WorkspaceBatchItem({
    required this.source,
    required this.destination,
    required this.details,
    required this.execute,
    required this.detailValues,
  });
  final String source;
  final String destination;
  final String details;
  final Future<void> Function() execute;
  final Map<String, Object?> detailValues;
}

Future<WorkspaceClipboard> selectWorkspaceBatchSource(
  MobileRuntimeClient client,
  String workspaceId,
  MobileWorkspaceDirectoryEntry entry, {
  required bool cut,
}) async {
  if (!workspaceBatchSupports(
    client,
    entry,
    cut ? WorkspaceBatchAction.move : WorkspaceBatchAction.copy,
  )) {
    throw StateError('Unsupported item: ${entry.relativePath}');
  }
  if (entry.isDirectory) {
    final selected = cut
        ? await client.selectWorkspaceDirectoryRelocation(
            workspaceId: workspaceId,
            relativePath: entry.relativePath,
          )
        : await client.selectWorkspaceDirectoryCopy(
            workspaceId: workspaceId,
            relativePath: entry.relativePath,
          );
    if (selected.workspaceId != workspaceId ||
        selected.relativePath != entry.relativePath ||
        selected.destination.isNotEmpty ||
        (!cut && selected.totalBytes == null)) {
      throw StateError('Folder selection changed.');
    }
    return WorkspaceFolderClipboard(client, selected, cut: cut);
  }
  final selected = cut
      ? await client.selectWorkspaceRegularMove(
          workspaceId: workspaceId,
          relativePath: entry.relativePath,
        )
      : await client.selectWorkspaceRegularCopy(
          workspaceId: workspaceId,
          relativePath: entry.relativePath,
        );
  if (selected.workspaceId != workspaceId ||
      selected.relativePath != entry.relativePath ||
      selected.sizeBytes != entry.sizeBytes) {
    throw StateError('File selection changed.');
  }
  return cut
      ? WorkspaceFileCutClipboard(client, selected)
      : WorkspaceFileCopyClipboard(client, selected);
}

/// Preserve the original basename for a move and an ordinary cross-folder
/// copy. Same-folder copies get a unique, reviewed " copy" name. Never
/// silently rename an occupied destination in another folder.
List<(String, String)> planWorkspaceBatchDestinations(
  WorkspaceBatchClipboard clipboard,
  String directory,
  Set<String> existing,
) {
  final reserved = existing.map((path) => path.toLowerCase()).toSet();
  final planned = <(String, String)>[];
  for (final selected in clipboard.entries) {
    final path = selected.relativePath;
    final slash = path.lastIndexOf('/');
    final parent = slash < 0 ? '' : path.substring(0, slash);
    final original = path.substring(slash + 1);
    var name = original;
    if (!clipboard.cut && parent.toLowerCase() == directory.toLowerCase()) {
      name = selected is WorkspaceFolderClipboard
          ? '$original copy'
          : suggestWorkspaceDuplicateName(original);
      final first = name;
      var number = 2;
      while (reserved.contains(
        (directory.isEmpty ? name : '$directory/$name').toLowerCase(),
      )) {
        if (number > maxWorkspaceDirectoryBatch + 100) {
          throw StateError('Too many name collisions.');
        }
        name = selected is WorkspaceFolderClipboard
            ? '$first $number'
            : _numberedCopy(first, number);
        number++;
      }
    }
    final destination = workspaceCopyPath(path, directory, name);
    if (selected is WorkspaceFolderClipboard &&
        destination.toLowerCase().startsWith('${path.toLowerCase()}/')) {
      throw ArgumentError('Cannot copy or move a folder into itself.');
    }
    if (!reserved.add(destination.toLowerCase())) {
      throw StateError('Destination exists: $destination');
    }
    planned.add((name, destination));
  }
  return planned;
}

String _numberedCopy(String name, int number) {
  final dot = name.lastIndexOf('.');
  return dot > 0
      ? '${name.substring(0, dot)} $number${name.substring(dot)}'
      : '$name $number';
}

Future<WorkspaceBatchItem> prepareWorkspaceBatchDestination(
  String workspaceId,
  WorkspaceClipboard selected,
  String directory,
  String name,
  String destination,
) async {
  final client = selected.source;
  if (selected is WorkspaceFolderClipboard) {
    final review = selected.cut
        ? await client.reviewWorkspaceDirectoryRelocation(
            source: selected.selection,
            destinationDirectory: directory,
            newName: name,
          )
        : await client.reviewWorkspaceDirectoryCopy(
            source: selected.selection,
            destinationDirectory: directory,
            newName: name,
          );
    if (review.workspaceId != workspaceId ||
        review.relativePath != selected.relativePath ||
        review.destination != destination ||
        review.entryCount != selected.selection.entryCount ||
        (!selected.cut && review.totalBytes != selected.selection.totalBytes)) {
      throw StateError('Folder destination review changed.');
    }
    return WorkspaceBatchItem(
      source: selected.relativePath,
      destination: destination,
      details: review.totalBytes == null
          ? '{count} entries'
          : '{count} entries · {bytes} bytes',
      detailValues: {'count': review.entryCount, 'bytes': review.totalBytes},
      execute: () async {
        final receipt = selected.cut
            ? await client.relocateWorkspaceDirectory(review)
            : await client.copyWorkspaceDirectory(review);
        if (receipt != destination) {
          throw StateError('Unexpected folder receipt.');
        }
      },
    );
  }
  final source = switch (selected) {
    WorkspaceFileCutClipboard item => item.selection,
    WorkspaceFileCopyClipboard item => item.selection,
    _ => throw StateError('Unsupported batch clipboard entry'),
  };
  final review = selected.cut
      ? await client.reviewWorkspaceRegularMove(
          source: source,
          destinationDirectory: directory,
        )
      : await client.reviewWorkspaceRegularCopy(
          source: source,
          destinationDirectory: directory,
          newName: name,
        );
  if (review.workspaceId != workspaceId ||
      review.relativePath != selected.relativePath ||
      review.destination != destination ||
      review.sizeBytes != source.sizeBytes) {
    throw StateError('File destination review changed.');
  }
  return WorkspaceBatchItem(
    source: selected.relativePath,
    destination: destination,
    details: '{count} bytes',
    detailValues: {'count': review.sizeBytes},
    execute: () async {
      final receipt = selected.cut
          ? await client.moveWorkspaceRegularFile(review)
          : await client.copyWorkspaceRegularFile(review);
      if (receipt != destination) throw StateError('Unexpected file receipt.');
    },
  );
}

Future<WorkspaceBatchItem> prepareWorkspaceBatchRecovery(
  MobileRuntimeClient client,
  String workspaceId,
  MobileWorkspaceDirectoryEntry entry,
  bool crossVolume,
) async {
  final review = await client.reviewWorkspaceNativeTrash(
    workspaceId: workspaceId,
    relativePath: entry.relativePath,
    isDirectory: entry.isDirectory,
  );
  if (review.workspaceId != workspaceId ||
      review.relativePath != entry.relativePath ||
      review.isDirectory != entry.isDirectory ||
      (!entry.isDirectory && review.sizeBytes != entry.sizeBytes)) {
    throw StateError('Recovery review changed.');
  }
  return WorkspaceBatchItem(
    source: entry.relativePath,
    destination: 'Recovery',
    details: '{count} entries · {bytes} bytes',
    detailValues: {'count': review.entryCount, 'bytes': review.sizeBytes},
    execute: () async {
      final receipt = await client.moveWorkspaceNativeToTrash(
        review,
        allowCrossVolume: crossVolume,
      );
      if (!receipt.isNative ||
          receipt.relativePath != review.relativePath ||
          receipt.isDirectory != review.isDirectory ||
          receipt.sha256 != review.sha256 ||
          receipt.entryCount != review.entryCount ||
          receipt.sizeBytes != review.sizeBytes ||
          receipt.sourceCleanupPending ||
          (receipt.copyBased && !crossVolume)) {
        throw StateError('Unexpected recovery receipt.');
      }
    },
  );
}

Future<WorkspaceBatchItem> prepareWorkspaceBatchRename(
  MobileRuntimeClient client,
  String workspaceId,
  String directory,
  WorkspaceRenameItem item,
  bool Function() current,
) async {
  final entry = item.entry;
  if (entry.isDirectory) {
    final selected = await selectWorkspaceBatchSource(
      client,
      workspaceId,
      entry,
      cut: true,
    );
    if (!current()) throw StateError('Batch scope changed.');
    return prepareWorkspaceBatchDestination(
      workspaceId,
      selected,
      directory,
      item.name,
      item.destination,
    );
  }
  final reviewed = await client.reviewWorkspaceRegularRename(
    workspaceId: workspaceId,
    relativePath: entry.relativePath,
    newName: item.name,
  );
  if (reviewed.workspaceId != workspaceId ||
      reviewed.relativePath != entry.relativePath ||
      reviewed.destination != item.destination ||
      reviewed.sizeBytes != entry.sizeBytes) {
    throw StateError('File rename review changed.');
  }
  return WorkspaceBatchItem(
    source: entry.relativePath,
    destination: item.destination,
    details: '{count} bytes',
    detailValues: {'count': reviewed.sizeBytes},
    execute: () async {
      final receipt = await client.renameWorkspaceRegularFile(reviewed);
      if (receipt != item.destination) {
        throw StateError('Unexpected rename receipt.');
      }
    },
  );
}

/// Reviews the sources one by one. Returns null when [isCurrent] ended, so a
/// selection never mixes two connections or folders.
Future<WorkspaceBatchClipboard?> selectWorkspaceBatchClipboard({
  required MobileRuntimeClient client,
  required String workspaceId,
  required List<MobileWorkspaceDirectoryEntry> entries,
  required bool cut,
  required bool Function() isCurrent,
  void Function(String path)? onReviewing,
}) async {
  final items = <WorkspaceClipboard>[];
  for (final entry in entries) {
    if (!isCurrent()) return null;
    onReviewing?.call(entry.relativePath);
    items.add(
      await selectWorkspaceBatchSource(client, workspaceId, entry, cut: cut),
    );
    if (!isCurrent()) return null;
  }
  return WorkspaceBatchClipboard(client, items, cut: cut);
}

typedef WorkspaceBatchStep = Future<WorkspaceBatchItem> Function();

enum WorkspaceBatchItemState { completed, unconfirmed, notAttempted }

/// One batch from its review to its result. Nothing is written before every
/// item was reviewed and the user approved. [isCurrent] is asked again before
/// each write, so a batch ends when another Host, workspace or folder is shown.
class WorkspaceDirectoryBatch {
  WorkspaceDirectoryBatch({required this.isCurrent});

  final bool Function() isCurrent;
  List<WorkspaceBatchItem> _items = const [];
  bool _approved = false;
  int _confirmed = 0;
  int? _unconfirmed;

  List<WorkspaceBatchItem> get items => _items;
  bool get approved => _approved;
  int get confirmed => _confirmed;
  bool get hasUnconfirmed => _unconfirmed != null;
  int get notAttempted =>
      _items.length - _confirmed - (_unconfirmed == null ? 0 : 1);

  WorkspaceBatchItemState stateOf(int index) => index < _confirmed
      ? WorkspaceBatchItemState.completed
      : index == _unconfirmed
      ? WorkspaceBatchItemState.unconfirmed
      : WorkspaceBatchItemState.notAttempted;

  Future<void> review(List<WorkspaceBatchStep> steps) async {
    final reviewed = <WorkspaceBatchItem>[];
    for (final step in steps) {
      if (!isCurrent()) throw StateError('Batch scope changed.');
      reviewed.add(await step());
      if (!isCurrent()) throw StateError('Batch scope changed.');
    }
    _items = List.unmodifiable(reviewed);
  }

  /// False when the reviewed place is no longer shown.
  bool approve() => _approved = _items.isNotEmpty && isCurrent();

  /// Stops at the first item without a confirmed answer. It may have been
  /// done, so neither it nor the rest is tried again.
  Future<void> run({
    required void Function(
      WorkspaceBatchItem item,
      Object error,
      StackTrace trace,
    )
    onUnconfirmed,
  }) async {
    if (!_approved) throw StateError('The batch was not approved.');
    for (var i = 0; i < _items.length; i++) {
      if (!isCurrent()) break;
      try {
        await _items[i].execute();
        _confirmed++;
      } on Object catch (error, trace) {
        _unconfirmed = i;
        onUnconfirmed(_items[i], error, trace);
        break;
      }
    }
  }
}
