import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/management/domain/path_text.dart';
import 'package:alera_web/src/features/management/presentation/management_files.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Lets things be put into the composer of a chat. Files of this computer are
/// attached, whether pasted or dropped anywhere on the page. The group chat
/// takes projects, workspaces and Agents as what a message is about, and other
/// paths are written into the draft. Nothing is sent.
class const ChatDropArea({
  super.key,
  required final ManagementComposerEditor editor,

  /// The folder that the files on screen are relative to.
  required final String? workspacePath,
  required final Widget child,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<ChatDropArea> createState() => _ChatDropAreaState();
}

class _ChatDropAreaState extends ConsumerState<ChatDropArea> {
  late final void Function() _stopReceiving;
  bool _writing = false;
  bool _files = false;

  bool get _attachable => widget.editor.editable && widget.editor.attachable;

  @override
  void initState() {
    super.initState();
    _stopReceiving = ref
        .read(terminalTransferProvider)
        .receive(
          // A dialog on top has the page to itself.
          isCurrent: () => mounted && (ModalRoute.isCurrentOf(context) ?? true),
          acceptsPaste: () => _writing && _attachable,
          onFiles: (files) => unawaited(_attach(files)),
          onHover: (over) {
            if (mounted) setState(() => _files = over);
          },
        );
  }

  @override
  void dispose() {
    _stopReceiving();
    super.dispose();
  }

  Future<void> _attach(List<LocalFile> files) async {
    if (!_attachable) return;
    try {
      final read = await readManagementFiles(files);
      if (mounted && _attachable) widget.editor.attach(read);
    } on ManagementAttachmentTooLarge {
      _explain('A file is larger than 10 MB and was not attached.');
    } on Object {
      _explain('The file could not be read.');
    }
  }

  void _explain(String problem) {
    if (mounted) showError(context, LocalizedError(problem, const {}));
  }

  /// What dropping [data] does, or null when it does nothing here.
  ({String hint, VoidCallback drop})? _meaning(Object? data) {
    final editor = widget.editor;
    if (!editor.editable) return null;
    if (editor is ManagementRoomComposerEditor && data is SidebarPlace) {
      final place = data.place;
      if (editor.placeHint(place) case final hint?) {
        return (hint: hint, drop: () => editor.choosePlace(place));
      }
    }
    if (data is! PathDrag) return null;
    final path = wholePath(widget.workspacePath, data.path);
    return (
      hint: context.tr('Drop to insert the path'),
      drop: () => editor.edit((draft) => insertPath(draft, path)),
    );
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onFocusChange: (inside) => _writing = inside,
    child: DragTarget<Object>(
      onWillAcceptWithDetails: (drag) => _meaning(drag.data) != null,
      onAcceptWithDetails: (drag) => _meaning(drag.data)?.drop(),
      builder: (context, dropping, _) {
        final hint = _files && _attachable
            ? context.tr('Drop to attach')
            : _meaning(dropping.firstOrNull)?.hint;
        return Stack(
          children: [
            widget.child,
            if (hint != null)
              Positioned.fill(
                child: IgnorePointer(
                  child: DecoratedBox(
                    key: const Key('chat-drop-hint'),
                    decoration: BoxDecoration(
                      color: AleraTokens.surfaceElevated,
                      border: Border.all(color: AleraTokens.accent),
                      borderRadius: .circular(AleraTokens.radiusMd),
                    ),
                    child: Center(
                      child: Text(
                        hint,
                        maxLines: 1,
                        overflow: .ellipsis,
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
