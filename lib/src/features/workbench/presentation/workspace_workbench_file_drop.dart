part of 'workspace_workbench_view.dart';

/// Hands dropped files of the computer to every pane without passing them
/// through each layout level.
class const _DroppedFilesScope({
  required final OpenDroppedFilesCallback? onOpen,
  required super.child,
}) extends InheritedWidget {
  static OpenDroppedFilesCallback? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_DroppedFilesScope>()?.onOpen;

  @override
  bool updateShouldNotify(_DroppedFilesScope oldWidget) =>
      onOpen != oldWidget.onOpen;
}

/// Opens files of the computer that are dropped on [child] as tabs.
class const _FileDropArea({
  required final String groupId,
  required final Widget child,
  final bool enabled = true,
}) extends StatefulWidget {
  @override
  State<_FileDropArea> createState() => _FileDropAreaState();
}

class _FileDropAreaState extends State<_FileDropArea> {
  bool _hovered = false;

  void _hover(bool hovered) {
    if (mounted && hovered != _hovered) setState(() => _hovered = hovered);
  }

  void _over(DropEventDetails details) =>
      _hover(fileDropReaches(context, details.globalPosition));

  @override
  Widget build(BuildContext context) {
    final onOpen = _DroppedFilesScope.maybeOf(context);
    return DropTarget(
      enable: widget.enabled && onOpen != null,
      onDragEntered: _over,
      onDragUpdated: _over,
      onDragExited: (_) => _hover(false),
      onDragDone: (details) {
        final reached = fileDropReaches(context, details.globalPosition);
        _hover(false);
        if (!reached) return;
        onOpen?.call(<String>[
          for (final file in details.files) file.path,
        ], targetGroupId: widget.groupId);
      },
      // Empty space of the pane counts as well.
      child: MetaData(
        behavior: HitTestBehavior.translucent,
        child: Stack(
          fit: StackFit.passthrough,
          children: <Widget>[
            widget.child,
            if (_hovered)
              Positioned.fill(
                child: IgnorePointer(
                  child: DecoratedBox(
                    key: ValueKey<String>('file-drop-hint:${widget.groupId}'),
                    decoration: BoxDecoration(
                      color: AleraTokens.accentSubtle,
                      border: Border.all(color: AleraTokens.accent),
                      borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                    ),
                    child: Center(
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                          color: AleraTokens.surfaceElevated,
                          borderRadius: BorderRadius.circular(
                            AleraTokens.radiusMd,
                          ),
                        ),
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: AleraTokens.space12,
                            vertical: AleraTokens.space4,
                          ),
                          child: Text(
                            context.tr('Drop to open the files'),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
