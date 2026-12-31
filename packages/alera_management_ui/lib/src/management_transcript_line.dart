import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart' show SemanticsRole;

import 'management_chat_cadence.dart';
import 'management_localizations.dart';

/// Words of the person and of the Agent.
TextStyle managementBody(BuildContext context) =>
    (Theme.of(context).textTheme.bodyMedium ?? const TextStyle()).copyWith(
      height: 20 / 13,
    );

String managementDuration(Duration value) {
  final seconds = value.inSeconds;
  return [
    if (seconds >= 3600) '${seconds ~/ 3600}h',
    if (seconds >= 60) '${seconds ~/ 60 % 60}m',
    '${seconds % 60}s',
  ].join(' ');
}

/// One quiet line in the transcript that may open to details.
class ManagementTranscriptLine extends StatefulWidget {
  const ManagementTranscriptLine({
    super.key,
    required this.label,
    required this.touch,
    this.icon,
    this.trailing,
    this.badge,
    this.failed = false,
    this.strong = false,
    this.pulsing = false,
    this.open,
    this.onTap,
  });
  final String label;
  final bool touch;
  final IconData? icon;
  final String? trailing;
  final Widget? badge;
  final bool failed;

  /// Reports something, so it stands out from the lines around it.
  final bool strong;

  /// Something behind this line is still going on.
  final bool pulsing;

  /// Null when there is nothing to open.
  final bool? open;
  final VoidCallback? onTap;

  @override
  State<ManagementTranscriptLine> createState() =>
      _ManagementTranscriptLineState();
}

class _ManagementTranscriptLineState extends State<ManagementTranscriptLine> {
  bool _near = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = colors.onSurfaceVariant;
    final open = widget.open;
    final words = Text(
      widget.label,
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
      style: managementBody(context).copyWith(
        fontWeight: widget.strong ? FontWeight.w600 : null,
        color:
            widget.strong || widget.pulsing || _near && widget.onTap != null
            ? colors.onSurface
            : muted,
        fontFeatures: const [FontFeature.tabularFigures()],
      ),
    );
    final line = ConstrainedBox(
      constraints: BoxConstraints(minHeight: widget.touch ? 40 : 24),
      child: Row(
        children: [
          if (widget.icon != null) ...[
            Icon(
              widget.icon,
              size: 14,
              color: widget.failed
                  ? colors.error.withValues(alpha: 0.7)
                  : widget.strong
                  ? colors.primary
                  : muted,
            ),
            const SizedBox(width: 6),
          ],
          Flexible(
            child: widget.pulsing ? ManagementPulse(child: words) : words,
          ),
          if (widget.trailing case final trailing?) ...[
            const SizedBox(width: 6),
            Flexible(
              child: Text(
                trailing,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(color: muted),
              ),
            ),
          ],
          if (widget.badge case final badge?) ...[
            const SizedBox(width: 6),
            badge,
          ],
          if (open != null) ...[
            const SizedBox(width: 4),
            Opacity(
              opacity: open || _near || widget.touch ? 1 : 0,
              child: Icon(
                open ? Icons.expand_more : Icons.chevron_right,
                size: 14,
                color: muted,
              ),
            ),
          ],
        ],
      ),
    );
    if (widget.onTap == null) return line;
    return Semantics(
      button: true,
      expanded: open,
      child: InkWell(
        onTap: widget.onTap,
        onHover: (near) => setState(() => _near = near),
        onFocusChange: (near) => setState(() => _near = near),
        // The words and the arrow brighten instead.
        hoverColor: Colors.transparent,
        focusColor: Colors.transparent,
        highlightColor: Colors.transparent,
        splashColor: Colors.transparent,
        borderRadius: BorderRadius.circular(6),
        child: line,
      ),
    );
  }
}

/// Steps through [frames] a few times a second instead of on every vsync,
/// because it may stay on screen for a whole long turn.
class _ManagementSteps extends StatefulWidget {
  const _ManagementSteps({
    required this.every,
    required this.frames,
    required this.builder,
  });
  final Duration every;
  final int frames;
  final Widget Function(int frame) builder;

  @override
  State<_ManagementSteps> createState() => _ManagementStepsState();
}

class _ManagementStepsState extends State<_ManagementSteps> {
  bool _listening = false;
  int _frame = 0;

  int get _stepTicks => math.max(
    1,
    (widget.every.inMilliseconds / ManagementChatCadence.step.inMilliseconds)
        .round(),
  );

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final disabled = MediaQuery.maybeDisableAnimationsOf(context) == true;
    if (disabled) {
      _stopListening();
    } else if (!_listening) {
      _listening = true;
      ManagementChatCadence.instance.addListener(_onTick);
    }
  }

  void _onTick() {
    if (!mounted) {
      _stopListening();
      return;
    }
    if (ManagementChatCadence.instance.tick % _stepTicks != 0) return;
    setState(() => _frame = (_frame + 1) % widget.frames);
  }

  void _stopListening() {
    if (!_listening) return;
    _listening = false;
    ManagementChatCadence.instance.removeListener(_onTick);
  }

  @override
  void dispose() {
    _stopListening();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      RepaintBoundary(child: widget.builder(_frame));
}

class ManagementPulse extends StatelessWidget {
  const ManagementPulse({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => _ManagementSteps(
    every: const Duration(milliseconds: 500),
    frames: 4,
    builder: (frame) =>
        Opacity(opacity: const [1.0, 0.75, 0.5, 0.75][frame], child: child),
  );
}

class ManagementSpinner extends StatelessWidget {
  const ManagementSpinner({
    super.key,
    this.size = 14,
    this.color,
    this.strokeWidth = 1.5,
  }) : _indeterminate = false,
       semanticsLabel = null,
       semanticsValue = null;

  /// Uses Material loading defaults while advancing at the shared cadence.
  const ManagementSpinner.indeterminate({
    super.key,
    this.size = 36,
    this.color,
    this.strokeWidth,
    this.semanticsLabel,
    this.semanticsValue,
  }) : _indeterminate = true;

  final double size;
  final Color? color;
  final double? strokeWidth;
  final String? semanticsLabel;
  final String? semanticsValue;
  final bool _indeterminate;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final indicatorTheme = ProgressIndicatorTheme.of(context);
    final spinner = _ManagementSteps(
      every: const Duration(milliseconds: 200),
      frames: 8,
      builder: (frame) => Transform.rotate(
        angle: frame * math.pi / 4,
        child: SizedBox.square(
          dimension: size,
          child: CircularProgressIndicator(
            value: 0.3,
            strokeWidth:
                strokeWidth ??
                (_indeterminate ? indicatorTheme.strokeWidth ?? 4 : 1.5),
            color:
                color ??
                (_indeterminate
                    ? indicatorTheme.color ?? theme.colorScheme.primary
                    : theme.colorScheme.onSurfaceVariant),
          ),
        ),
      ),
    );

    if (!_indeterminate) return spinner;

    return Semantics(
      label: semanticsLabel,
      value: semanticsValue,
      role: SemanticsRole.loadingSpinner,
      // The fixed arc is decorative; expose the original indeterminate role.
      child: ExcludeSemantics(child: spinner),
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
      if (open) ManagementThoughtText(text: text),
    ],
  );
}

class ManagementThoughtText extends StatelessWidget {
  const ManagementThoughtText({super.key, required this.text});
  final String text;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(maxHeight: 320),
    child: SingleChildScrollView(
      primary: false,
      padding: const EdgeInsets.only(left: 20, top: 2, bottom: 6),
      child: SelectableText(
        text.trim(),
        style: managementBody(context)
            .copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
      ),
    ),
  );
}

/// What the Agent is doing now, at the end of a running turn. The bar of the
/// turn says for how long.
class ManagementActivityLine extends StatefulWidget {
  const ManagementActivityLine({
    super.key,
    required this.label,
    required this.touch,
    this.thought = '',
    this.open = false,
    this.onTap,
    this.waiting = false,
  });
  final String label;
  final bool touch;

  /// What the Agent considers at the moment, shown when [open].
  final String thought;
  final bool open;
  final VoidCallback? onTap;

  /// The turn waits for a person, so nothing appears to be moving.
  final bool waiting;

  @override
  State<ManagementActivityLine> createState() => _ManagementActivityLineState();
}

class _ManagementActivityLineState extends State<ManagementActivityLine> {
  bool _near = false;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final line = ConstrainedBox(
      constraints: BoxConstraints(minHeight: widget.touch ? 40 : 24),
      child: Row(
        children: [
          SizedBox.square(
            dimension: 16,
            child: Center(
              child: widget.waiting
                  ? Icon(
                      Icons.mark_chat_unread_outlined,
                      size: 14,
                      color: colors.onSurfaceVariant,
                    )
                  : const ManagementSpinner(),
            ),
          ),
          const SizedBox(width: 6),
          Flexible(
            child: Text(
              widget.label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: managementBody(context),
            ),
          ),
          if (widget.onTap != null) ...[
            const SizedBox(width: 4),
            Opacity(
              opacity: widget.open || _near || widget.touch ? 1 : 0,
              child: Icon(
                widget.open ? Icons.expand_more : Icons.chevron_right,
                size: 14,
                color: colors.onSurfaceVariant,
              ),
            ),
          ],
        ],
      ),
    );
    return Semantics(
      liveRegion: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (widget.onTap == null)
            line
          else
            InkWell(
              onTap: widget.onTap,
              onHover: (near) => setState(() => _near = near),
              hoverColor: Colors.transparent,
              child: line,
            ),
          if (widget.open) ManagementThoughtText(text: widget.thought),
        ],
      ),
    );
  }
}
