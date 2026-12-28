import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementRoomPlace;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// A path on the Host being dragged: relative to the workspace on screen for
/// its files, and absolute for a workspace.
class const PathDrag(final String path);

/// Something of the sidebar that the group chat can be told about.
abstract interface class SidebarPlace {
  ManagementRoomPlace get place;
}

/// A project, or an Agent in its terminal. Nothing else takes them.
class const PlaceDrag(@override final ManagementRoomPlace place)
    implements SidebarPlace;

/// A workspace is also a folder for a terminal and for the chat of a Bot.
class const WorkspaceDrag(
  super.path, {
  @override required final ManagementRoomPlace place,
}) extends PathDrag implements SidebarPlace;

/// Lets [child] be dragged to a terminal, which then types its [path].
class const PathDraggable({
  super.key,
  required final String path,
  required final Widget child,
  final IconData icon = LucideIcons.file,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      DragSource(data: PathDrag(path), label: path, icon: icon, child: child);
}

/// Lets [child] be dragged with the mouse. [label] follows the pointer.
class const DragSource({
  super.key,
  required final Object data,
  required final String label,
  required final IconData icon,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _SidewaysDraggable(
    data: data,
    dragAnchorStrategy: pointerDragAnchorStrategy,
    feedback: Material(
      color: AleraTokens.surfaceElevated,
      shape: RoundedRectangleBorder(
        borderRadius: .circular(AleraTokens.radiusMd),
        side: const BorderSide(color: AleraTokens.border),
      ),
      child: Container(
        constraints: const BoxConstraints(
          maxWidth: AleraWebTokens.sidebarDefaultWidth,
        ),
        padding: const EdgeInsets.symmetric(
          horizontal: AleraTokens.space8,
          vertical: AleraTokens.space6,
        ),
        child: Row(
          mainAxisSize: .min,
          spacing: AleraTokens.space6,
          children: [
            Icon(icon, size: AleraWebTokens.iconMd),
            Flexible(
              child: Text(
                label,
                maxLines: 1,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          ],
        ),
      ),
    ),
    child: child,
  );
}

/// Starts sideways and only after a real move. A plain [Draggable] takes every
/// click during which the mouse moves by more than a pixel.
class const _SidewaysDraggable({
  required super.data,
  required super.feedback,
  required super.child,
  super.dragAnchorStrategy,
}) extends Draggable<Object> {
  this : super(affinity: .horizontal);

  @override
  MultiDragGestureRecognizer createRecognizer(
    GestureMultiDragStartCallback onStart,
  ) => _PathDragRecognizer(
    debugOwner: this,
    // A finger scrolls the list and swipes the drawers.
    supportedDevices: const {.mouse, .stylus},
  )..onStart = onStart;
}

class _PathDragRecognizer({super.debugOwner, super.supportedDevices})
    extends MultiDragGestureRecognizer {
  @override
  MultiDragPointerState createNewPointerState(PointerDownEvent event) =>
      _PathDragPointer(event.position, event.kind, gestureSettings);

  @override
  String get debugDescription => 'path drag';
}

class _PathDragPointer(super.initialPosition, super.kind, super.gestureSettings)
    extends MultiDragPointerState {
  @override
  void checkForResolutionAfterMove() {
    if (pendingDelta!.dx.abs() > kTouchSlop) resolve(.accepted);
  }

  @override
  void accepted(GestureMultiDragStartCallback starter) =>
      starter(initialPosition);
}

/// Calls [onDrop] with a path dropped on [child].
class const PathDropArea({
  super.key,
  required final ValueChanged<String> onDrop,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => DragTarget<PathDrag>(
    onAcceptWithDetails: (drag) => onDrop(drag.data.path),
    builder: (context, dropping, _) => Stack(
      fit: .expand,
      children: [
        child,
        if (dropping.isNotEmpty)
          const IgnorePointer(
            child: ColoredBox(color: AleraTokens.accentSubtle),
          ),
      ],
    ),
  );
}
