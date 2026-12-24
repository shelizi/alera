import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_attachments.dart';
import 'management_localizations.dart';
import 'management_markdown.dart';
import 'management_text_reveal.dart';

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

String managementDuration(Duration value) {
  final seconds = value.inSeconds;
  String two(int n) => n.toString().padLeft(2, '0');
  if (seconds < 60) return '${seconds}s';
  if (seconds < 3600) return '${seconds ~/ 60}m ${two(seconds % 60)}s';
  return '${seconds ~/ 3600}h ${two(seconds ~/ 60 % 60)}m';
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
  });
  final String text;
  final bool touch;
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
    unawaited(Clipboard.setData(ClipboardData(text: widget.text)));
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
              : _hovered || _focused || _copied != null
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
    this.expanded = false,
    this.onExpanded,
    this.sending = false,
    this.attachments = const [],
    this.actions = const [],
  });
  final String text;
  final bool touch;
  final bool expanded;
  final ValueChanged<bool>? onExpanded;
  final bool sending;
  final List<ManagementAttachment> attachments;
  final List<ManagementRowAction> actions;

  static const _foldLines = 12;
  static const _foldChars = 1200;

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
            color: colors.surfaceContainerHigh,
            borderRadius: BorderRadius.circular(12),
            border: Border.all(color: colors.outlineVariant),
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              SelectableText(
                text,
                maxLines: folded ? _foldLines : null,
                scrollPhysics: folded
                    ? const NeverScrollableScrollPhysics()
                    : null,
                style: theme.textTheme.bodyMedium,
              ),
              if (_folds && onExpanded != null)
                TextButton(
                  onPressed: () => onExpanded!(!expanded),
                  child: ManagementText(
                    expanded ? 'Show Less' : 'Show Full Message',
                  ),
                ),
            ],
          ),
        ),
      ),
    );
    final bubble = attachments.isEmpty
        ? words
        : Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              ManagementAttachmentChips(
                items: attachments,
                localFiles: !touch,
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
    this.actions = const [],
  });
  final String text;
  final bool touch;
  final int shown;
  final ValueChanged<int> onShown;
  final List<ManagementRowAction> actions;

  @override
  Widget build(BuildContext context) => _ManagementRowActions(
    text: text,
    touch: touch,
    alignment: CrossAxisAlignment.start,
    actions: actions,
    child: SizedBox(
      width: double.infinity,
      child: ManagementTextReveal(
        text: text,
        shown: shown,
        onShown: onShown,
        builder: (context, visible, _) => ManagementMarkdown(source: visible),
      ),
    ),
  );
}

/// One quiet line in the transcript that may open to details.
class ManagementTranscriptLine extends StatelessWidget {
  const ManagementTranscriptLine({
    super.key,
    required this.label,
    required this.touch,
    this.icon,
    this.trailing,
    this.badge,
    this.failed = false,
    this.open,
    this.onTap,
  });
  final String label;
  final bool touch;
  final IconData? icon;
  final String? trailing;
  final Widget? badge;
  final bool failed;

  /// Null when there is nothing to open.
  final bool? open;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    final line = ConstrainedBox(
      constraints: BoxConstraints(minHeight: touch ? 40 : 26),
      child: Row(
        children: [
          if (icon != null) ...[
            Icon(
              icon,
              size: 15,
              color: failed ? theme.colorScheme.error : muted,
            ),
            const SizedBox(width: 6),
          ],
          Flexible(
            child: Text(
              label,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodyMedium?.copyWith(color: muted),
            ),
          ),
          if (trailing != null) ...[
            const SizedBox(width: 6),
            Text(
              trailing!,
              style: theme.textTheme.labelSmall?.copyWith(
                color: failed ? theme.colorScheme.error : muted,
              ),
            ),
          ],
          if (badge != null) ...[const SizedBox(width: 6), badge!],
          if (open != null) ...[
            const SizedBox(width: 4),
            Icon(
              open! ? Icons.expand_more : Icons.chevron_right,
              size: 16,
              color: muted,
            ),
          ],
        ],
      ),
    );
    if (onTap == null) return line;
    return Semantics(
      button: true,
      expanded: open,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(6),
        child: line,
      ),
    );
  }
}

/// What the Agent thought before it went on, closed until someone asks.
class ManagementThought extends StatelessWidget {
  const ManagementThought({
    super.key,
    required this.text,
    required this.touch,
    required this.open,
    required this.onTap,
  });
  final String text;
  final bool touch;
  final bool open;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      ManagementTranscriptLine(
        label: managementText(context, 'Thought'),
        icon: Icons.psychology_outlined,
        touch: touch,
        open: open,
        onTap: onTap,
      ),
      if (open)
        Container(
          margin: const EdgeInsets.only(left: 7, bottom: 6),
          padding: const EdgeInsets.only(left: 13),
          decoration: BoxDecoration(
            border: Border(
              left: BorderSide(
                color: Theme.of(context).colorScheme.outlineVariant,
              ),
            ),
          ),
          child: SelectableText(
            text.trim(),
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: Theme.of(context).colorScheme.onSurfaceVariant,
              height: 1.5,
            ),
          ),
        ),
    ],
  );
}

/// What the Agent is doing now, at the end of a running turn.
///
/// It steps twice a second instead of animating every vsync, because it may
/// stay on screen for a whole long turn.
class ManagementActivityLine extends StatefulWidget {
  const ManagementActivityLine({
    super.key,
    required this.label,
    required this.touch,
    this.startedAt,
    this.waiting = false,
  });
  final String label;
  final bool touch;
  final DateTime? startedAt;

  /// The turn waits for a person, so nothing appears to be moving.
  final bool waiting;

  @override
  State<ManagementActivityLine> createState() => _ManagementActivityLineState();
}

class _ManagementActivityLineState extends State<ManagementActivityLine> {
  late final Timer _timer;
  int _step = 0;

  @override
  void initState() {
    super.initState();
    _timer = Timer.periodic(const Duration(milliseconds: 500), (_) {
      if (mounted) setState(() => _step++);
    });
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final still =
        widget.waiting || MediaQuery.maybeDisableAnimationsOf(context) == true;
    final started = widget.startedAt;
    return Semantics(
      liveRegion: true,
      label: widget.label,
      child: ExcludeSemantics(
        child: ConstrainedBox(
          constraints: BoxConstraints(minHeight: widget.touch ? 40 : 26),
          child: Row(
            children: [
              for (var i = 0; i < 3; i++)
                Padding(
                  padding: const EdgeInsets.only(right: 3),
                  child: Opacity(
                    opacity: still || _step % 3 == i ? 1 : 0.3,
                    child: Icon(
                      Icons.circle,
                      size: 6,
                      color: theme.colorScheme.primary,
                    ),
                  ),
                ),
              const SizedBox(width: 5),
              Flexible(
                child: Text(
                  widget.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodyMedium,
                ),
              ),
              if (started != null) ...[
                const SizedBox(width: 8),
                Text(
                  managementDuration(DateTime.now().difference(started)),
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
