import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';

/// An entry of the group chat with the arrow that replies to it, and the same
/// behind a right click, or a long press on a phone.
class ManagementRoomMessageMenu extends StatelessWidget {
  const ManagementRoomMessageMenu({
    super.key,
    required this.text,
    required this.touch,
    required this.reply,
    required this.child,
  });
  final String text;
  final bool touch;
  final VoidCallback? reply;
  final Widget child;

  /// What is marked in this entry. The menu takes the place of the one that
  /// the text itself would show.
  String _marked(BuildContext context) {
    final field = FocusManager.instance.primaryFocus?.context;
    final value = field
        ?.findAncestorStateOfType<EditableTextState>()
        ?.textEditingValue;
    if (value == null || !value.selection.isValid) return '';
    var inside = false;
    field!.visitAncestorElements((element) {
      inside = identical(element, context);
      return !inside;
    });
    return inside ? value.selection.textInside(value.text) : '';
  }

  Future<void> _open(BuildContext context, Offset at) async {
    final marked = _marked(context);
    final words = text.trim();
    final overlay =
        Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
    PopupMenuItem<VoidCallback> item(
      IconData icon,
      String label,
      VoidCallback action,
    ) => PopupMenuItem(
      value: action,
      height: touch ? 48 : 32,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        spacing: 8,
        children: [Icon(icon, size: 14), Text(managementText(context, label))],
      ),
    );
    void copy(String text) => Clipboard.setData(ClipboardData(text: text));
    final items = [
      if (reply case final reply?) item(Icons.reply, 'Reply', reply),
      if (marked.isNotEmpty) item(Icons.copy, 'Copy', () => copy(marked)),
      if (words.isNotEmpty)
        item(Icons.copy_all, 'Copy message', () => copy(words)),
    ];
    if (items.isEmpty) return;
    final action = await showMenu<VoidCallback>(
      context: context,
      position: RelativeRect.fromRect(
        overlay.globalToLocal(at) & Size.zero,
        Offset.zero & overlay.size,
      ),
      items: items,
    );
    action?.call();
  }

  @override
  Widget build(BuildContext context) {
    final size = touch ? 40.0 : 28.0;
    return RawGestureDetector(
      behavior: HitTestBehavior.translucent,
      gestures: touch
          ? {
              LongPressGestureRecognizer:
                  GestureRecognizerFactoryWithHandlers<
                    LongPressGestureRecognizer
                  >(
                    // Before the text starts to mark a word.
                    () => LongPressGestureRecognizer(
                      duration: const Duration(milliseconds: 400),
                    ),
                    (recognizer) =>
                        recognizer.onLongPressStart = (details) =>
                            _open(context, details.globalPosition),
                  ),
            }
          : {
              _SecondaryClick:
                  GestureRecognizerFactoryWithHandlers<_SecondaryClick>(
                    _SecondaryClick.new,
                    (recognizer) =>
                        recognizer.onClick = (at) => _open(context, at),
                  ),
            },
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Expanded(child: child),
          if (reply != null)
            IconButton(
              tooltip: managementText(context, 'Reply'),
              onPressed: reply,
              iconSize: 14,
              padding: EdgeInsets.zero,
              constraints: BoxConstraints.tightFor(width: size, height: size),
              style: IconButton.styleFrom(
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                foregroundColor: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
              icon: const Icon(Icons.reply),
            ),
        ],
      ),
    );
  }
}

/// Wins at once, because selectable text below it wants the same click.
class _SecondaryClick extends OneSequenceGestureRecognizer {
  _SecondaryClick()
    : super(allowedButtonsFilter: (buttons) => buttons == kSecondaryButton);
  ValueChanged<Offset>? onClick;

  @override
  void addAllowedPointer(PointerDownEvent event) {
    super.addAllowedPointer(event);
    resolve(GestureDisposition.accepted);
  }

  @override
  void handleEvent(PointerEvent event) {
    if (event is PointerUpEvent) onClick?.call(event.position);
    stopTrackingIfPointerNoLongerDown(event);
  }

  @override
  void didStopTrackingLastPointer(int pointer) {}

  @override
  String get debugDescription => 'secondary click';
}
