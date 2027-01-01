import 'dart:async';

import 'package:alera_shared/chat_card_words.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';
import 'management_room_sent.dart';
import 'management_selection.dart';
import 'management_swipe_to_reply.dart';
import 'management_transcript_line.dart';

/// An entry of the group chat with the arrow that replies to it, and the same
/// behind a right click, or a long press on a phone.
class ManagementRoomMessageMenu extends StatelessWidget {
  const ManagementRoomMessageMenu({
    super.key,
    required this.text,
    required this.touch,
    required this.reply,
    this.showRelations,
    this.takeBack,
    this.pinned = false,
    this.pin,
    required this.builder,
  });
  final String text;
  final bool touch;
  final VoidCallback? reply;

  /// Shows what it belongs to. Null for an older Host.
  final VoidCallback? showRelations;

  /// Asks its reader to ignore it.
  final VoidCallback? takeBack;

  /// Pins it, or removes the pin when it is [pinned].
  final VoidCallback? pin;
  final bool pinned;

  /// Gets the buttons, which belong inside of the entry, so nobody takes them
  /// for those of its neighbor.
  final Widget Function(List<Widget> tools) builder;

  /// What is marked in this entry. The menu takes the place of the one that
  /// the text itself would show.
  String _marked(BuildContext context) {
    final field = FocusManager.instance.primaryFocus?.context;
    final marked = field
        ?.findAncestorStateOfType<ManagementSelectionState>()
        ?.marked;
    if (marked == null) return '';
    var inside = false;
    field!.visitAncestorElements((element) {
      inside = identical(element, context);
      return !inside;
    });
    return inside ? marked : '';
  }

  static void copy(String text) =>
      unawaited(Clipboard.setData(ClipboardData(text: chatCardWords(text))));

  static void _select(BuildContext context, String words) {
    final locale = managementLocale(context);
    unawaited(
      showModalBottomSheet<void>(
        context: context,
        isScrollControlled: true,
        showDragHandle: true,
        builder: (sheet) => ManagementLocaleScope(
          locale: locale,
          child: ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: MediaQuery.sizeOf(sheet).height * 0.8,
            ),
            child: SafeArea(
              child: SingleChildScrollView(
                padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
                child: SelectableText(words, style: managementBody(sheet)),
              ),
            ),
          ),
        ),
      ),
    );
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
        children: [
          Icon(icon, size: 14),
          Flexible(child: Text(managementText(context, label))),
        ],
      ),
    );
    final items = [
      if (reply case final reply?) item(Icons.reply, 'Reply', reply),
      if (marked.isNotEmpty) item(Icons.copy, 'Copy', () => copy(marked)),
      if (words.isNotEmpty)
        item(Icons.copy_all, 'Copy message', () => copy(words)),
      // The long press that would mark a word opens this menu instead.
      if (touch && words.isNotEmpty)
        item(Icons.text_fields, 'Select Text', () => _select(context, words)),
      if (showRelations case final show?)
        item(Icons.account_tree_outlined, 'Show Related Messages', show),
      if (takeBack case final back?) item(Icons.undo, 'Take Back', back),
      if (pin case final pin?)
        item(
          Icons.push_pin_outlined,
          pinned ? 'Unpin Message' : 'Pin Message',
          pin,
        ),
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
    Widget button(IconData icon, String label, VoidCallback action) =>
        managementEntryButton(
          context,
          icon: icon,
          label: label,
          touch: touch,
          onPressed: action,
          // The two that a finger looks for.
          size: touch ? const Size(44, 40) : null,
        );
    final entry = RawGestureDetector(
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
      child: builder([
        if (text.trim().isNotEmpty)
          button(Icons.copy, 'Copy message', () => copy(text.trim())),
        if (reply case final reply?) button(Icons.reply, 'Reply', reply),
      ]),
    );
    return touch ? ManagementSwipeToReply(onReply: reply, child: entry) : entry;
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
