import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/management_agent/application/management_path_text.dart';
import 'package:alera/src/features/workbench/presentation/file_drop_hit_test.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

/// Lets things be dropped on the chat composer. The path of a worktree is
/// written into the draft, and files of the computer are attached to it, or
/// their paths are written where the Host takes no files. Nothing is sent.
Widget managementComposerDropTarget(
  BuildContext context,
  ManagementComposerEditor editor,
  Widget composer,
) => _ComposerDropTarget(editor: editor, composer: composer);

class _ComposerDropTarget extends StatefulWidget {
  const _ComposerDropTarget({required this.editor, required this.composer});
  final ManagementComposerEditor editor;
  final Widget composer;

  @override
  State<_ComposerDropTarget> createState() => _ComposerDropTargetState();
}

class _ComposerDropTargetState extends State<_ComposerDropTarget> {
  /// Files of the computer are over it.
  bool _files = false;

  ManagementComposerEditor get _editor => widget.editor;

  void _hover(bool files) {
    if (files != _files) setState(() => _files = files);
  }

  void _over(DropEventDetails details) => _hover(
    _editor.editable && fileDropReaches(context, details.globalPosition),
  );

  void _drop(DropDoneDetails details) {
    _hover(false);
    if (!_editor.editable ||
        !fileDropReaches(context, details.globalPosition)) {
      return;
    }
    final paths = [for (final file in details.files) file.path];
    if (_editor.attachable) {
      _editor.attach(paths.map(ManagementAttachment.file).toList());
    } else {
      _editor.edit((draft) => insertManagementPaths(draft, paths));
    }
  }

  @override
  Widget build(BuildContext context) => DropTarget(
    onDragEntered: _over,
    onDragUpdated: _over,
    onDragExited: (_) => _hover(false),
    onDragDone: _drop,
    child: DragTarget<TerminalPathDragPayload>(
      onWillAcceptWithDetails: (_) => _editor.editable,
      onAcceptWithDetails: (details) => _editor.edit(
        (draft) => insertManagementPaths(draft, details.data.paths),
      ),
      builder: (context, candidates, _) {
        final hint = candidates.isEmpty && !_files
            ? null
            : context.tr(
                _files && _editor.attachable
                    ? 'Drop to attach'
                    : 'Drop to insert the path',
              );
        return Stack(
          children: [
            widget.composer,
            if (hint != null)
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
                        hint,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                    ),
                  ),
                ),
              ),
          ],
        );
      },
    ),
  );
}
