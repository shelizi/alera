import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/management_agent/application/management_path_text.dart';
import 'package:alera/src/features/management_agent/infra/windows_floating_window.dart';
import 'package:alera/src/features/workbench/presentation/file_drop_hit_test.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

/// Lets things be dropped on the chat composer. The path of a worktree is
/// written into the draft, and files of the computer are attached to it.
/// Nothing is sent.
Widget managementComposerDropTarget(
  BuildContext context,
  ManagementComposerEditor editor,
  Widget composer,
) => DropTarget(
  onDragDone: (details) {
    if (!editor.attachable ||
        !fileDropReaches(context, details.globalPosition)) {
      return;
    }
    editor.attach([
      for (final file in details.files) ManagementAttachment.file(file.path),
    ]);
  },
  child: _pathDropTarget(editor, composer),
);

/// The same in a window other than the main one. The drop plugin only reports
/// the main window, whose places mean nothing here, so [drops] does it.
Widget managementWindowComposerDropTarget(
  BuildContext context,
  ManagementComposerEditor editor,
  Widget composer,
  Stream<ManagementWindowDrop> drops,
) => _WindowFileDrop(
  drops: drops,
  onFiles: (paths) {
    if (!editor.attachable) return;
    editor.attach([for (final path in paths) ManagementAttachment.file(path)]);
  },
  child: _pathDropTarget(editor, composer),
);

Widget _pathDropTarget(ManagementComposerEditor editor, Widget composer) =>
    DragTarget<TerminalPathDragPayload>(
      onWillAcceptWithDetails: (_) => editor.editable,
      onAcceptWithDetails: (details) => editor.edit(
        (draft) => insertManagementPaths(draft, details.data.paths),
      ),
      builder: (context, candidates, _) => Stack(
        children: [
          composer,
          if (candidates.isNotEmpty)
            Positioned.fill(
              child: IgnorePointer(
                child: DecoratedBox(
                  key: const Key('management-composer-drop-hint'),
                  decoration: BoxDecoration(
                    color: AleraTokens.surfaceElevated,
                    border: Border.all(color: AleraTokens.accent),
                    borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                  ),
                  child: Center(
                    child: Text(
                      context.tr('Drop to insert the path'),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );

class _WindowFileDrop extends StatefulWidget {
  const _WindowFileDrop({
    required this.drops,
    required this.onFiles,
    required this.child,
  });
  final Stream<ManagementWindowDrop> drops;
  final ValueChanged<List<String>> onFiles;
  final Widget child;

  @override
  State<_WindowFileDrop> createState() => _WindowFileDropState();
}

class _WindowFileDropState extends State<_WindowFileDrop> {
  late final StreamSubscription<ManagementWindowDrop> _drops;

  @override
  void initState() {
    super.initState();
    _drops = widget.drops.listen((drop) {
      if (!mounted) return;
      final view = View.of(context);
      if (drop.viewId == view.viewId &&
          fileDropReaches(context, drop.point / view.devicePixelRatio)) {
        widget.onFiles(drop.paths);
      }
    });
  }

  @override
  void dispose() {
    unawaited(_drops.cancel());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
