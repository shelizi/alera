import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_actions.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

enum FileAction(final String label) {
  newFile('New File'),
  newFolder('New Folder'),
  upload('Upload Files'),
  rename('Rename'),
  move('Move To...'),
  copy('Copy To...'),
  history('View File History'),
  copyPath('Copy Relative Path'),
  delete('Delete'),
  recentlyDeleted('Recently Deleted'),
}

IconData _icon(FileAction action) => switch (action) {
  .newFile => LucideIcons.filePlus,
  .newFolder => LucideIcons.folderPlus,
  .upload => LucideIcons.upload,
  .rename => LucideIcons.pencil,
  .move => LucideIcons.folderInput,
  .copy => LucideIcons.copy,
  .history => LucideIcons.history,
  .copyPath => LucideIcons.clipboard,
  .delete => LucideIcons.trash2,
  .recentlyDeleted => LucideIcons.archiveRestore,
};

/// What can be done with [entry], or with the workspace itself when it is null.
List<FileAction> fileActions(
  WorkspaceFileActions actions,
  MobileWorkspaceDirectoryEntry? entry,
) {
  final client = actions.client;
  return [
    if (entry == null || entry.isDirectory) ...[
      if (client.supportsWorkspaceTextCreate) .newFile,
      if (client.supportsWorkspaceDirectoryCreate) .newFolder,
      if (client.supportsWorkspaceUpload) .upload,
    ],
    if (entry != null) ...[
      if (actions.canRename(entry)) .rename,
      if (actions.canMove(entry)) .move,
      if (actions.canCopy(entry)) .copy,
      if (!entry.isDirectory && client.supportsWorkspaceGitFileHistory)
        .history,
      .copyPath,
    ],
    if (client.supportsWorkspaceNativeTrash)
      entry == null ? .recentlyDeleted : .delete,
  ];
}

List<MenuEntry> fileMenu(
  WorkspaceFileActions actions,
  MobileWorkspaceDirectoryEntry? entry, {
  required bool enabled,
  required ValueChanged<FileAction> onSelected,
}) => [
  for (final action in fileActions(actions, entry))
    .new(
      label: action.label,
      icon: _icon(action),
      onSelected: enabled ? () => onSelected(action) : null,
    ),
];

/// Opens the menu of [entry]. Not shown when the Host supports none of it.
class const FileMenu({
  super.key,
  required final WorkspaceFileActions actions,
  required final MobileWorkspaceDirectoryEntry? entry,
  required final bool enabled,
  required final ValueChanged<FileAction> onSelected,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final entries = fileMenu(
      actions,
      entry,
      enabled: enabled,
      onSelected: onSelected,
    );
    if (entries.isEmpty) return const SizedBox.shrink();
    return Builder(
      builder: (context) => IconAction(
        tooltip: entry == null ? 'New and Deleted Files' : 'File Actions',
        icon: entry == null ? LucideIcons.plus : LucideIcons.ellipsis,
        onPressed: enabled
            ? () => unawaited(showMenuBelow(context, entries))
            : null,
      ),
    );
  }
}
