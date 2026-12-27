import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/features/workbench/domain/source_control.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/file_history_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// What can be done with one changed file. Actions that are null are off.
void showChangeMenu(
  BuildContext context,
  Offset position, {
  required ChangeRow change,
  required MobileRuntimeClient? client,
  required String workspaceId,
  required ValueChanged<WorkbenchDocument> onOpen,
  required void Function(List<String> paths, {required bool stage})? onStage,
  required ValueChanged<List<String>>? onDiscard,
  required ValueChanged<String>? onIgnore,
}) {
  final (item, area) = change;
  final path = item.relativePath;
  final staged = area == .staged;
  unawaited(
    showContextMenu(context, position, [
      .new(
        label: 'Open Changes',
        icon: LucideIcons.fileDiff,
        onSelected: () => onOpen(.new(path: path, area: area)),
      ),
      .new(
        label: 'Open File',
        icon: LucideIcons.fileText,
        onSelected: item.status == 'deleted'
            ? null
            : () => onOpen(.new(path: path)),
      ),
      MenuEntry.divider,
      .new(
        label: staged ? 'Unstage' : 'Stage',
        icon: staged ? LucideIcons.minus : LucideIcons.plus,
        onSelected: onStage == null
            ? null
            : () => onStage([path], stage: !staged),
      ),
      // Discarding an untracked file would delete its only copy.
      if (area == .unstaged)
        .new(
          label: 'Discard Changes',
          icon: LucideIcons.undo2,
          onSelected: onDiscard == null ? null : () => onDiscard([path]),
        ),
      if (area == .untracked && (client?.supportsWorkspaceGitIgnore ?? false))
        .new(
          label: 'Add to .gitignore',
          icon: LucideIcons.eyeOff,
          onSelected: onIgnore == null ? null : () => onIgnore(path),
        ),
      MenuEntry.divider,
      if (area != .untracked &&
          client != null &&
          client.supportsWorkspaceGitFileHistory)
        .new(
          label: 'View File History',
          icon: LucideIcons.history,
          onSelected: () => unawaited(
            showDialog<void>(
              context: context,
              builder: (_) => FileHistoryDialog(
                client: client,
                workspaceId: workspaceId,
                path: path,
                onOpen: onOpen,
              ),
            ),
          ),
        ),
      .new(
        label: 'Copy Relative Path',
        icon: LucideIcons.copy,
        onSelected: () => unawaited(Clipboard.setData(.new(text: path))),
      ),
    ]),
  );
}
