import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/management_agent/application/management_path_text.dart';
import 'package:alera/src/features/management_agent/infra/windows_floating_window.dart';
import 'package:alera/src/features/workbench/presentation/file_drop_hit_test.dart';
import 'package:alera/src/features/workbench/presentation/sidebar_place_drag.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/material.dart';

/// Lets things be dropped on the chat composer. The group chat takes projects,
/// worktrees and Agents as what a message is about. Other paths are written
/// into the draft, and files of the computer are attached to it, or their
/// paths are written where the Host takes no files. Nothing is sent.
Widget managementComposerDropTarget(
  BuildContext context,
  ManagementComposerEditor editor,
  Widget composer,
) => _ComposerDropTarget(editor: editor, composer: composer);

/// The same in a window other than the main one. The drop plugin only reports
/// the main window, whose places mean nothing here, so [drops] does it.
Widget managementWindowComposerDropTarget(
  BuildContext context,
  ManagementComposerEditor editor,
  Widget composer,
  Stream<ManagementWindowDrop> drops,
) => _ComposerDropTarget(editor: editor, composer: composer, drops: drops);

class _ComposerDropTarget extends StatefulWidget {
  const _ComposerDropTarget({
    required this.editor,
    required this.composer,
    this.drops,
  });
  final ManagementComposerEditor editor;
  final Widget composer;

  /// Null in the main window.
  final Stream<ManagementWindowDrop>? drops;

  @override
  State<_ComposerDropTarget> createState() => _ComposerDropTargetState();
}

class _ComposerDropTargetState extends State<_ComposerDropTarget> {
  /// Files of the computer are over it.
  bool _files = false;

  StreamSubscription<ManagementWindowDrop>? _drops;

  ManagementComposerEditor get _editor => widget.editor;

  @override
  void initState() {
    super.initState();
    _drops = widget.drops?.listen((drop) {
      if (!mounted) return;
      final view = View.of(context);
      if (drop.viewId == view.viewId) {
        _take(drop.paths, drop.point / view.devicePixelRatio);
      }
    });
  }

  @override
  void dispose() {
    unawaited(_drops?.cancel());
    super.dispose();
  }

  void _hover(bool files) {
    if (files != _files) setState(() => _files = files);
  }

  void _over(DropEventDetails details) => _hover(
    _editor.editable && fileDropReaches(context, details.globalPosition),
  );

  void _drop(DropDoneDetails details) {
    _hover(false);
    _take([
      for (final file in details.files) file.path,
    ], details.globalPosition);
  }

  void _take(List<String> paths, Offset at) {
    if (!_editor.editable || !fileDropReaches(context, at)) return;
    if (_editor.attachable) {
      _editor.attach(paths.map(ManagementAttachment.file).toList());
    } else {
      _editor.edit((draft) => insertManagementPaths(draft, paths));
    }
  }

  /// What dropping [data] does, or null when it does nothing here.
  ({String hint, VoidCallback drop})? _meaning(Object? data) {
    final editor = _editor;
    if (!editor.editable) return null;
    if (editor is ManagementRoomComposerEditor && data is SidebarPlaceDrag) {
      final place = data.place;
      if (editor.placeHint(place) case final hint?) {
        return (hint: hint, drop: () => editor.choosePlace(place));
      }
    }
    if (data is! TerminalPathDragPayload) return null;
    return (
      hint: context.tr('Drop to insert the path'),
      drop: () =>
          editor.edit((draft) => insertManagementPaths(draft, data.paths)),
    );
  }

  @override
  Widget build(BuildContext context) {
    final target = DragTarget<Object>(
      onWillAcceptWithDetails: (details) => _meaning(details.data) != null,
      onAcceptWithDetails: (details) => _meaning(details.data)?.drop(),
      builder: (context, candidates, _) {
        final hint = _files
            ? context.tr(
                _editor.attachable
                    ? 'Drop to attach'
                    : 'Drop to insert the path',
              )
            : _meaning(candidates.firstOrNull)?.hint;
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
    );
    if (widget.drops != null) return target;
    return DropTarget(
      onDragEntered: _over,
      onDragUpdated: _over,
      onDragExited: (_) => _hover(false),
      onDragDone: _drop,
      child: target,
    );
  }
}
