import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_shared/chat_card_words.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_attachments.dart';
import 'management_editor_context_card.dart';
import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_markdown.dart';
import 'management_room_origin.dart';
import 'management_text_reveal.dart';
import 'management_transcript_line.dart';
import 'management_web_links.dart';

/// Reading width of the transcript and the composer below it.
const managementColumnWidth = 736.0;

class ManagementColumn extends StatelessWidget {
  const ManagementColumn({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => Align(
    alignment: Alignment.topCenter,
    heightFactor: 1,
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: managementColumnWidth),
      child: SizedBox(width: double.infinity, child: child),
    ),
  );
}

typedef ManagementRowAction = ({
  String tooltip,
  IconData icon,
  VoidCallback onPressed,
});

/// The actions fade in under the pointer or keyboard focus. Their space is
/// reserved, so revealing them moves nothing. Touch has no hover and keeps them visible.
class _ManagementRowActions extends StatefulWidget {
  const _ManagementRowActions({
    required this.text,
    required this.touch,
    required this.alignment,
    required this.child,
    this.actions = const [],
    this.always = false,
  });
  final String text;
  final bool touch;

  /// Visible without a pointer, on the newest answer.
  final bool always;
  final CrossAxisAlignment alignment;
  final Widget child;
  final List<ManagementRowAction> actions;

  @override
  State<_ManagementRowActions> createState() => _ManagementRowActionsState();
}

class _ManagementRowActionsState extends State<_ManagementRowActions> {
  bool _hovered = false;
  bool _focused = false;
  Timer? _copied;

  @override
  void dispose() {
    _copied?.cancel();
    super.dispose();
  }

  void _copy() {
    unawaited(
      Clipboard.setData(ClipboardData(text: chatCardWords(widget.text))),
    );
    _copied?.cancel();
    setState(() {
      _copied = Timer(const Duration(milliseconds: 1500), () {
        if (mounted) setState(() => _copied = null);
      });
    });
  }

  Widget _button(String tooltip, IconData icon, VoidCallback onPressed) =>
      IconButton(
        tooltip: managementText(context, tooltip),
        onPressed: onPressed,
        iconSize: 14,
        padding: EdgeInsets.zero,
        constraints: BoxConstraints.tightFor(
          width: widget.touch ? 40 : 24,
          height: widget.touch ? 32 : 24,
        ),
        style: IconButton.styleFrom(
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          foregroundColor: Theme.of(context).colorScheme.onSurfaceVariant,
        ),
        icon: Icon(icon),
      );

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: Column(
      crossAxisAlignment: widget.alignment,
      children: [
        widget.child,
        AnimatedOpacity(
          duration: const Duration(milliseconds: 120),
          opacity: widget.touch
              ? 0.7
              : widget.always || _hovered || _focused || _copied != null
              ? 1
              : 0,
          child: Focus(
            canRequestFocus: false,
            onFocusChange: (focused) => setState(() => _focused = focused),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (widget.text.isNotEmpty)
                  _button(
                    'Copy message',
                    _copied == null ? Icons.copy_outlined : Icons.check,
                    _copy,
                  ),
                for (final action in widget.actions)
                  _button(action.tooltip, action.icon, action.onPressed),
              ],
            ),
          ),
        ),
      ],
    ),
  );
}

/// The person's own message: a bubble at the right, folded when long.
class ManagementUserBubble extends StatelessWidget {
  const ManagementUserBubble({
    super.key,
    required this.text,
    required this.touch,
    this.localFiles,
    this.expanded = false,
    this.onExpanded,
    this.sending = false,
    this.attachments = const [],
    this.project,
    this.actions = const [],
    this.editorContext,
    this.room,
  });
  final ManagementEditorContext? editorContext;

  /// Set for a message of the group chat.
  final ManagementRoomOrigin? room;
  final String text;
  final bool touch;

  /// The name of the project it is about.
  final String? project;

  /// Whether the path of an attachment is one of this device. Null: only
  /// without [touch].
  final bool? localFiles;
  final bool expanded;
  final ValueChanged<bool>? onExpanded;
  final bool sending;
  final List<ManagementAttachment> attachments;
  final List<ManagementRowAction> actions;

  static const _foldLines = 8;
  static const _foldChars = 600;

  bool get _folds =>
      text.length > _foldChars || '\n'.allMatches(text).length >= _foldLines;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final folded = _folds && !expanded;
    final words = LayoutBuilder(
      builder: (context, constraints) => ConstrainedBox(
        constraints: BoxConstraints(maxWidth: constraints.maxWidth * 0.8),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
          decoration: BoxDecoration(
            color: colors.secondaryContainer,
            borderRadius: BorderRadius.circular(14),
            border: Border.all(color: colors.outlineVariant),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              if (project case final project?)
                Text(
                  '# $project',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: ManagementColors.link,
                  ),
                ),
              ManagementSelectableWords(
                text,
                maxLines: folded ? _foldLines : null,
                scrollPhysics: folded
                    ? const NeverScrollableScrollPhysics()
                    : null,
                style: managementBody(context),
              ),
              if (_folds && onExpanded != null)
                TextButton(
                  onPressed: () => onExpanded!(!expanded),
                  style: TextButton.styleFrom(
                    minimumSize: Size(0, touch ? 36 : 24),
                    padding: const EdgeInsets.symmetric(horizontal: 6),
                    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    foregroundColor: colors.onSurfaceVariant,
                    textStyle: theme.textTheme.bodySmall,
                  ),
                  child: ManagementText(
                    expanded ? 'Show Less' : 'Show Full Message',
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    final bubble = attachments.isEmpty && editorContext == null && room == null
        ? words
        : Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              if (room case final room?)
                ManagementRoomOriginTag(room, touch: touch),
              if (editorContext case final attached?)
                ManagementEditorContextCard(attached),
              if (attachments.isNotEmpty)
                ManagementAttachmentChips(
                  items: attachments,
                  localFiles: localFiles ?? !touch,
                  alignment: WrapAlignment.end,
                ),
              if (text.isNotEmpty) ...[const SizedBox(height: 6), words],
            ],
          );
    if (sending) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          Align(
            alignment: Alignment.centerRight,
            heightFactor: 1,
            child: bubble,
          ),
          SizedBox(
            height: touch ? 32 : 24,
            child: Align(
              alignment: Alignment.centerRight,
              child: ManagementText(
                'Sending…',
                style: theme.textTheme.labelSmall?.copyWith(
                  color: colors.onSurfaceVariant,
                ),
              ),
            ),
          ),
        ],
      );
    }
    return Align(
      alignment: Alignment.centerRight,
      heightFactor: 1,
      child: _ManagementRowActions(
        text: text,
        touch: touch,
        alignment: CrossAxisAlignment.end,
        actions: actions,
        child: bubble,
      ),
    );
  }
}

/// The Agent's words, directly on the page.
class ManagementAnswer extends StatelessWidget {
  const ManagementAnswer({
    super.key,
    required this.text,
    required this.touch,
    required this.shown,
    required this.onShown,
    this.actions,
    this.newest = false,
  });
  final String text;
  final bool touch;
  final int shown;
  final ValueChanged<int> onShown;

  /// Null until these are the last words of a response that is over.
  final List<ManagementRowAction>? actions;
  final bool newest;

  @override
  Widget build(BuildContext context) {
    final words = SizedBox(
      width: double.infinity,
      child: ManagementTextReveal(
        text: text,
        shown: shown,
        onShown: onShown,
        builder: (context, visible, _) => ManagementMarkdown(source: visible),
      ),
    );
    final shownWords = text.contains('alera-edit:')
        ? Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [words, ManagementEditReviewButton(text)],
          )
        : words;
    final actions = this.actions;
    if (actions == null) return shownWords;
    return _ManagementRowActions(
      text: text,
      touch: touch,
      always: newest,
      alignment: CrossAxisAlignment.start,
      actions: actions,
      child: shownWords,
    );
  }
}
