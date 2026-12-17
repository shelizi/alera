part of 'workspace_directory_browser_screen.dart';

const _maxExplorerBatch = 50;

enum _BatchAction { copy, move, rename, recovery }

String _batchLabel(_BatchAction action) => switch (action) {
  _BatchAction.copy => 'Copy',
  _BatchAction.move => 'Move',
  _BatchAction.rename => 'Rename',
  _BatchAction.recovery => 'Move to recovery',
};

bool _batchSupports(MobileRuntimeClient client, MobileWorkspaceDirectoryEntry entry, _BatchAction action) {
  if (!entry.isDirectory &&
      (entry.sizeBytes < 0 || entry.sizeBytes > maxMobileWorkspaceRegularRenameBytes)) {
    return false;
  }
  return switch (action) {
    _BatchAction.copy => entry.isDirectory ? client.supportsWorkspaceDirectoryCopy : client.supportsWorkspaceRegularCopy,
    _BatchAction.move => entry.isDirectory ? client.supportsWorkspaceDirectoryRelocate : client.supportsWorkspaceRegularMove,
    _BatchAction.rename => entry.isDirectory ? client.supportsWorkspaceDirectoryRelocate : client.supportsWorkspaceRegularRename,
    _BatchAction.recovery => client.supportsWorkspaceNativeTrash,
  };
}

class _BatchClipboard implements _ExplorerClipboard {
  _BatchClipboard(this.source, List<_ExplorerClipboard> entries, {required this.cut})
      : entries = List.unmodifiable(entries);

  @override
  final MobileRuntimeClient source;
  final List<_ExplorerClipboard> entries;
  @override
  final bool cut;
  @override
  String get relativePath => entries.first.relativePath;
  @override
  bool canPasteInto(String directory) => entries.every((item) => item.canPasteInto(directory));
}

class _BatchPrepared {
  const _BatchPrepared({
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
  final Map<String,Object?> detailValues;
}

Future<_ExplorerClipboard> _selectBatchSource(
  MobileRuntimeClient client,
  String workspaceId,
  MobileWorkspaceDirectoryEntry entry, {
  required bool cut,
}) async {
  if (!_batchSupports(client, entry, cut ? _BatchAction.move : _BatchAction.copy)) {
    throw StateError('Unsupported item: ${entry.relativePath}');
  }
  if (entry.isDirectory) {
    final selected = cut
        ? await client.selectWorkspaceDirectoryRelocation(workspaceId: workspaceId, relativePath: entry.relativePath)
        : await client.selectWorkspaceDirectoryCopy(workspaceId: workspaceId, relativePath: entry.relativePath);
    if (selected.workspaceId != workspaceId ||
        selected.relativePath != entry.relativePath || selected.destination.isNotEmpty ||
        (!cut && selected.totalBytes == null)) {
      throw StateError('Folder selection changed.');
    }
    return _FolderSelection(client, selected, cut: cut);
  }
  final selected = cut
      ? await client.selectWorkspaceRegularMove(workspaceId: workspaceId, relativePath: entry.relativePath)
      : await client.selectWorkspaceRegularCopy(workspaceId: workspaceId, relativePath: entry.relativePath);
  if (selected.workspaceId != workspaceId ||
      selected.relativePath != entry.relativePath || selected.sizeBytes != entry.sizeBytes) {
    throw StateError('File selection changed.');
  }
  return cut ? _RegularCut(client, selected) : _RegularCopy(client, selected);
}

/// Preserve the original basename for a move and an ordinary cross-folder
/// copy. Same-folder copies get a unique, reviewed " copy" name. Never
/// silently rename an occupied destination in another folder.
List<(String, String)> _batchDestinations(
  _BatchClipboard clipboard, String directory, Set<String> existing,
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
      name = selected is _FolderSelection ? '$original copy' : suggestWorkspaceDuplicateName(original);
      final first = name;
      var number = 2;
      while (reserved.contains((directory.isEmpty ? name : '$directory/$name').toLowerCase())) {
        if (number > _maxExplorerBatch + 100) throw StateError('Too many name collisions.');
        name = selected is _FolderSelection ? '$first $number' : _numberedCopy(first, number);
        number++;
      }
    }
    final destination = workspaceCopyPath(path, directory, name);
    if (selected is _FolderSelection && destination.toLowerCase().startsWith('${path.toLowerCase()}/')) {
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
  return dot > 0 ? '${name.substring(0, dot)} $number${name.substring(dot)}' : '$name $number';
}

Future<_BatchPrepared> _prepareBatchDestination(
  String workspaceId, _ExplorerClipboard selected, String directory, String name, String destination,
) async {
  final client = selected.source;
  if (selected is _FolderSelection) {
    final review = selected.cut
        ? await client.reviewWorkspaceDirectoryRelocation(source: selected.selection, destinationDirectory: directory, newName: name)
        : await client.reviewWorkspaceDirectoryCopy(source: selected.selection, destinationDirectory: directory, newName: name);
    if (review.workspaceId != workspaceId || review.relativePath != selected.relativePath ||
        review.destination != destination || review.entryCount != selected.selection.entryCount ||
        (!selected.cut && review.totalBytes != selected.selection.totalBytes)) {
      throw StateError('Folder destination review changed.');
    }
    return _BatchPrepared(
      source: selected.relativePath, destination: destination,
details: review.totalBytes==null?'{count} entries':'{count} entries · {bytes} bytes',detailValues:{'count':review.entryCount,'bytes':review.totalBytes},
      execute: () async {
        final receipt = selected.cut
            ? await client.relocateWorkspaceDirectory(review)
            : await client.copyWorkspaceDirectory(review);
        if (receipt != destination) throw StateError('Unexpected folder receipt.');
      },
    );
  }
  final source = switch (selected) {
    _RegularCut item => item.selection,
    _RegularCopy item => item.selection,
    _ => throw StateError('Unsupported batch clipboard entry'),
  };
  final review = selected.cut
      ? await client.reviewWorkspaceRegularMove(source: source, destinationDirectory: directory)
      : await client.reviewWorkspaceRegularCopy(source: source, destinationDirectory: directory, newName: name);
  if (review.workspaceId != workspaceId || review.relativePath != selected.relativePath ||
      review.destination != destination || review.sizeBytes != source.sizeBytes) {
    throw StateError('File destination review changed.');
  }
  return _BatchPrepared(
source: selected.relativePath, destination: destination, details:'{count} bytes',detailValues:{'count':review.sizeBytes},
    execute: () async {
      final receipt = selected.cut
          ? await client.moveWorkspaceRegularFile(review)
          : await client.copyWorkspaceRegularFile(review);
      if (receipt != destination) throw StateError('Unexpected file receipt.');
    },
  );
}

Future<_BatchPrepared> _prepareBatchRecovery(
  MobileRuntimeClient client, String workspaceId, MobileWorkspaceDirectoryEntry entry, bool crossVolume,
) async {
  final review = await client.reviewWorkspaceNativeTrash(
    workspaceId: workspaceId, relativePath: entry.relativePath, isDirectory: entry.isDirectory,
  );
  if (review.workspaceId != workspaceId || review.relativePath != entry.relativePath ||
      review.isDirectory != entry.isDirectory || (!entry.isDirectory && review.sizeBytes != entry.sizeBytes)) {
    throw StateError('Recovery review changed.');
  }
  return _BatchPrepared(
source: entry.relativePath, destination:'Recovery',details:'{count} entries · {bytes} bytes',detailValues:{'count':review.entryCount,'bytes':review.sizeBytes},
    execute: () async {
      final receipt = await client.moveWorkspaceNativeToTrash(review, allowCrossVolume: crossVolume);
      if (!receipt.isNative || receipt.relativePath != review.relativePath ||
          receipt.isDirectory != review.isDirectory || receipt.sha256 != review.sha256 ||
          receipt.entryCount != review.entryCount || receipt.sizeBytes != review.sizeBytes ||
          receipt.sourceCleanupPending || (receipt.copyBased && !crossVolume)) {
        throw StateError('Unexpected recovery receipt.');
      }
    },
  );
}
