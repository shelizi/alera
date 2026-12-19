import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_history_refs.dart';
import 'package:flutter/material.dart';

/// The commit row and its sliver prototype share the same text layout.
/// Keep subject and metadata in one flow instead of ListTile's separate
/// title/subtitle positioning, which assumes the title fits on one line.
class MobileGitHistoryCommitText extends StatelessWidget {
  const MobileGitHistoryCommitText({
    super.key,
    required this.metrics,
    this.reference,
    required this.subject,
    required this.identity,
    required this.date,
  });

  final MobileGitHistoryCommitTextMetrics metrics;
  final MobileGitRefLabel? reference;
  final String subject;
  final String identity;
  final String date;
  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (reference case final ref?)
          Tooltip(
            message: ref.tooltip,
            child: _slot(
              ref.label,
              metrics.referenceStyle,
              metrics.referenceHeight,
            ),
          ),
        _slot(
          subject,
          metrics.subjectStyle,
          metrics.subjectHeight,
          maxLines: 2,
        ),
        const SizedBox(height: AleraTokens.space4),
        _slot(identity, metrics.metadataStyle, metrics.metadataHeight),
        _slot(date, metrics.metadataStyle, metrics.metadataHeight),
      ],
    );
  }

  Widget _slot(
    String value,
    TextStyle style,
    double height, {
    int maxLines = 1,
  }) => SizedBox(
    height: height,
    child: ClipRect(
      // Let each paragraph use natural glyph metrics, but do not let
      // unusual fallback fonts paint into another part of the fixed row.
      child: Align(
        alignment: AlignmentDirectional.centerStart,
        child: Text(
          value,
          style: style,
          maxLines: maxLines,
          overflow: TextOverflow.ellipsis,
        ),
      ),
    ),
  );
}

/// Measure the shared slots once per list build at the current text scale.
/// This lets the sliver keep a uniform extent without forcing line metrics on
/// titles and names that use multiple scripts or emoji.
class MobileGitHistoryCommitTextMetrics {
  const MobileGitHistoryCommitTextMetrics._(
    this.referenceStyle,
    this.subjectStyle,
    this.metadataStyle,
    this.referenceHeight,
    this.subjectHeight,
    this.metadataHeight,
  );

  factory MobileGitHistoryCommitTextMetrics.measure(BuildContext context) {
    final theme = Theme.of(context);
    final fallback = DefaultTextStyle.of(context).style;
    final subject = theme.textTheme.bodyLarge ?? fallback;
    final metadata = (theme.textTheme.bodySmall ?? fallback).copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final reference = (theme.textTheme.labelMedium ?? fallback).copyWith(
      color: theme.colorScheme.primary,
    );
    final direction = Directionality.of(context);
    final locale = Localizations.maybeLocaleOf(context);
    final scaler = MediaQuery.textScalerOf(context);
    double heightFor(TextStyle style, int lines) {
      final painter = TextPainter(
        text: TextSpan(text: 'Ag 測試 あ 한 🙂', style: style),
        textDirection: direction,
        locale: locale,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      try {
        return (painter.height.ceilToDouble() + AleraTokens.space2) * lines;
      } finally {
        painter.dispose();
      }
    }

    return MobileGitHistoryCommitTextMetrics._(
      reference,
      subject,
      metadata,
      heightFor(reference, 1),
      heightFor(subject, 2),
      heightFor(metadata, 1),
    );
  }

  final TextStyle referenceStyle;
  final TextStyle subjectStyle;
  final TextStyle metadataStyle;
  final double referenceHeight;
  final double subjectHeight;
  final double metadataHeight;
}
