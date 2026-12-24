import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';

/// Keys of the messages that contain [query], oldest first.
List<String> managementFindMatches(
  List<ManagementMessage> messages,
  String query,
) {
  final wanted = query.trim().toLowerCase();
  if (wanted.isEmpty) return const [];
  return [
    for (final message in messages)
      if (message.kind != 'status' &&
          message.key != null &&
          (message.text.toLowerCase().contains(wanted) ||
              message.attachments.any(
                (item) => item.name.toLowerCase().contains(wanted),
              )))
        message.key!,
  ];
}

class ManagementFindBar extends StatelessWidget {
  const ManagementFindBar({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.count,
    required this.current,
    required this.loading,
    required this.onStep,
    required this.onClose,
  });
  final TextEditingController controller;
  final FocusNode focusNode;
  final int count;

  /// Counted from zero.
  final int? current;

  /// Earlier messages are still being read.
  final bool loading;
  final ValueChanged<int> onStep;
  final VoidCallback onClose;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final result = controller.text.trim().isEmpty
        ? ''
        : count == 0
        ? managementText(context, loading ? 'Searching…' : 'No matches')
        : '${(current ?? 0) + 1}/$count${loading ? '…' : ''}';
    return Material(
      elevation: 3,
      color: colors.surfaceContainerHigh,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(10),
        side: BorderSide(color: colors.outlineVariant),
      ),
      child: Focus(
        canRequestFocus: false,
        onKeyEvent: (_, event) {
          if (event is KeyUpEvent) return KeyEventResult.ignored;
          if (event.logicalKey == LogicalKeyboardKey.escape) {
            onClose();
            return KeyEventResult.handled;
          }
          if (event.logicalKey == LogicalKeyboardKey.enter &&
              !controller.value.composing.isValid) {
            onStep(HardwareKeyboard.instance.isShiftPressed ? -1 : 1);
            return KeyEventResult.handled;
          }
          return KeyEventResult.ignored;
        },
        child: Padding(
          padding: const EdgeInsets.only(left: 10),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              SizedBox(
                width: 150,
                child: TextField(
                  key: const ValueKey('management-find-input'),
                  controller: controller,
                  focusNode: focusNode,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: colors.onSurface,
                  ),
                  // The bar is the frame; the theme would draw a second one.
                  decoration: InputDecoration(
                    isCollapsed: true,
                    filled: false,
                    border: InputBorder.none,
                    enabledBorder: InputBorder.none,
                    focusedBorder: InputBorder.none,
                    hintText: managementText(context, 'Find in Chat'),
                  ),
                ),
              ),
              ConstrainedBox(
                constraints: const BoxConstraints(minWidth: 48),
                child: Text(
                  result,
                  textAlign: TextAlign.end,
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: colors.onSurfaceVariant,
                  ),
                ),
              ),
              for (final (tooltip, icon, action) in [
                (
                  'Previous Match',
                  Icons.keyboard_arrow_up,
                  count == 0 ? null : () => onStep(-1),
                ),
                (
                  'Next Match',
                  Icons.keyboard_arrow_down,
                  count == 0 ? null : () => onStep(1),
                ),
                ('Close', Icons.close, onClose),
              ])
                IconButton(
                  tooltip: managementText(context, tooltip),
                  iconSize: 16,
                  visualDensity: VisualDensity.compact,
                  onPressed: action,
                  icon: Icon(icon),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Lets the chat find a row that is on screen, and marks the current match.
class ManagementRowAnchor extends StatefulWidget {
  const ManagementRowAnchor({
    super.key,
    required this.id,
    required this.anchors,
    required this.marked,
    required this.child,
  });
  final String id;
  final Map<String, BuildContext> anchors;
  final bool marked;
  final Widget child;

  @override
  State<ManagementRowAnchor> createState() => _ManagementRowAnchorState();
}

class _ManagementRowAnchorState extends State<ManagementRowAnchor> {
  @override
  void initState() {
    super.initState();
    widget.anchors[widget.id] = context;
  }

  @override
  void didUpdateWidget(covariant ManagementRowAnchor oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.id == widget.id) return;
    _forget(oldWidget);
    widget.anchors[widget.id] = context;
  }

  void _forget(ManagementRowAnchor anchor) {
    if (identical(anchor.anchors[anchor.id], context)) {
      anchor.anchors.remove(anchor.id);
    }
  }

  @override
  void dispose() {
    _forget(widget);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.marked
      ? DecoratedBox(
          position: DecorationPosition.foreground,
          decoration: BoxDecoration(
            color: Theme.of(context).colorScheme.primary
                .withValues(alpha: 0.08),
            borderRadius: BorderRadius.circular(8),
            border: Border.all(color: Theme.of(context).colorScheme.primary),
          ),
          child: widget.child,
        )
      : widget.child;
}
