import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_actions.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

enum FileAction(final String label) {
  newFile('New File'),
  newFolder('New Folder'),
  rename('Rename'),
  delete('Delete'),
  recentlyDeleted('Recently Deleted'),
}

/// What can be done with [entry], or with the workspace itself when it is null.
/// Empty when the Host supports none of it.
class const FileMenu({
  super.key,
  required final WorkspaceFileActions actions,
  required final MobileWorkspaceDirectoryEntry? entry,
  required final bool enabled,
  required final ValueChanged<FileAction> onSelected,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final client = actions.client;
    final entry = this.entry;
    final choices = <FileAction>[
      if (entry == null || entry.isDirectory) ...[
        if (client.supportsWorkspaceTextCreate) .newFile,
        if (client.supportsWorkspaceDirectoryCreate) .newFolder,
      ],
      if (entry != null && actions.canRename(entry)) .rename,
      if (client.supportsWorkspaceNativeTrash)
        entry == null ? .recentlyDeleted : .delete,
    ];
    if (choices.isEmpty) return const SizedBox.shrink();
    return PopupMenuButton(
      tooltip: entry == null ? 'New and Deleted Files' : 'File Actions',
      enabled: enabled,
      onSelected: onSelected,
      icon: Icon(
        entry == null ? LucideIcons.plus : LucideIcons.ellipsis,
        size: AleraTokens.space16,
      ),
      itemBuilder: (_) => [
        for (final choice in choices)
          PopupMenuItem(value: choice, child: Text(choice.label)),
      ],
    );
  }
}
