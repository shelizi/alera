import 'package:alera/src/features/workbench/domain/terminal_path_paste.dart';
import 'package:alera/src/features/workbench/domain/workspace_relative_path.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:path/path.dart' as p;

String terminalAbsolutePath({
  required String rootPath,
  required String relativePath,
  p.Context? pathContext,
}) {
  if (relativePath.isEmpty) {
    return rootPath;
  }
  return (pathContext ?? p.context).joinAll(<String>[
    rootPath,
    ...relativePath.split('/'),
  ]);
}

abstract interface class TerminalPathDragPayload {
  Iterable<String> get paths;
}

class const TerminalPathDragData({required this.paths})
    implements TerminalPathDragPayload {
  @override
  final List<String> paths;
}

/// Path drag source for explorer and source control rows.
///
/// Starts after horizontal touch slop rather than [kLongPressTimeout], matching
/// desktop file-tree drag latency. Uses a horizontal multi-drag recognizer with
/// [kTouchSlop] for every pointer kind so:
/// - vertical pans still scroll the parent list
/// - mouse clicks with a few pixels of drift still fire row [onTap] (plain
///   [Draggable] uses [kPrecisePointerHitSlop] of 1px for mice and steals taps)
///
/// Explorer long-press / secondary-click context menus stay on a separate
/// gesture detector outside this widget.
class const TerminalPathDraggable<T extends Object>({
  super.key,
  required final T data,
  required final Widget feedback,
  required final Widget child,
  final DragUpdateCallback? onDragUpdate,
  final VoidCallback? onDragStarted,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return _TerminalPathDragSource<T>(
      data: data,
      feedback: feedback,
      onDragUpdate: onDragUpdate,
      onDragStarted: onDragStarted,
      childWhenDragging: Opacity(opacity: 0.45, child: child),
      child: child,
    );
  }
}

/// [Draggable] that recognizes path drags with horizontal [kTouchSlop].
class const _TerminalPathDragSource<T extends Object>({
  super.key,
  required super.child,
  required super.feedback,
  super.data,
  super.childWhenDragging,
  super.onDragUpdate,
  super.onDragStarted,
}) extends Draggable<T> {
  this : super(affinity: .horizontal);

  @override
  MultiDragGestureRecognizer createRecognizer(
    GestureMultiDragStartCallback onStart,
  ) {
    return _TerminalPathDragGestureRecognizer(
      debugOwner: this,
      allowedButtonsFilter: allowedButtonsFilter,
    )..onStart = onStart;
  }
}

/// Horizontal multi-drag that uses [kTouchSlop] for all pointer kinds.
///
/// [HorizontalMultiDragGestureRecognizer] still calls [computeHitSlop], which
/// is 1px for mice. That is too tight next to row taps ([kTouchSlop] = 18).
class _TerminalPathDragGestureRecognizer({
  super.debugOwner,
  super.allowedButtonsFilter,
}) extends MultiDragGestureRecognizer {
  @override
  MultiDragPointerState createNewPointerState(PointerDownEvent event) {
    return _TerminalPathDragPointerState(
      event.position,
      event.kind,
      gestureSettings,
    );
  }

  @override
  String get debugDescription => 'terminal path drag';
}

class _TerminalPathDragPointerState(
  super.initialPosition,
  super.kind,
  super.gestureSettings,
) extends MultiDragPointerState {
  @override
  void checkForResolutionAfterMove() {
    assert(pendingDelta != null);
    final slop = gestureSettings?.touchSlop ?? kTouchSlop;
    if (pendingDelta!.dx.abs() > slop) {
      resolve(.accepted);
    }
  }

  @override
  void accepted(GestureMultiDragStartCallback starter) {
    starter(initialPosition);
  }
}

/// Pastes paths into [session] after an OS or in-app drop.
///
/// Paths inside the session's workspace are pasted relative to the workspace
/// root; anything else keeps its absolute form. [readShell] says how to quote
/// them for this terminal. Nothing is submitted.
Future<void> handleTerminalPathDrop({
  required TerminalSessionHandle session,
  required Iterable<String> paths,
  Future<TerminalPasteShell?> Function()? readShell,
}) async {
  final workspacePath = session.workspacePath;
  final dropped = <String>[
    for (final path in paths)
      if (workspacePath == null)
        path
      else
        workspaceRelativePath(workspacePath: workspacePath, filePath: path) ??
            path,
  ];
  if (formatPathsForTerminalPaste(dropped).isEmpty) {
    return;
  }
  session.requestFocus();
  final shell = readShell == null ? null : await readShell();
  session.pasteText(formatPathsForTerminalPaste(dropped, shell: shell));
}
