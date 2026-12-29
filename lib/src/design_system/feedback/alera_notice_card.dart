import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

/// The raised box shared by toasts and [AleraNoticeCard].
class const AleraNoticeSurface({super.key, required final Widget child})
    extends StatelessWidget {
  static const double maxWidth = 380;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: AleraTokens.surfaceElevated,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        border: Border.all(color: AleraTokens.border),
        boxShadow: const <BoxShadow>[
          BoxShadow(
            color: AleraTokens.shadowSoft,
            blurRadius: 16,
            offset: Offset(0, 6),
          ),
        ],
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(
          horizontal: AleraTokens.space12,
          vertical: AleraTokens.space8,
        ),
        child: child,
      ),
    );
  }
}

/// A notice that stays until its owner removes it and can carry actions.
///
/// It is laid out beside the toasts, above the navigator, so it must not use
/// anything that needs an overlay, such as a tooltip. Texts are shown as given.
class const AleraNoticeCard({
  super.key,
  required final IconData icon,
  required final Color iconColor,
  required final String message,
  final String? detail,
  final bool busy = false,

  /// Between 0 and 1, or null while the end is unknown. Used when [busy].
  final double? progress,
  final List<Widget> actions = const <Widget>[],
}) extends StatelessWidget {
  /// Keeps a long system error from covering the workbench.
  static const double _maxTextHeight = 160;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context).textTheme;
    final detail = this.detail;
    return SizedBox(
      width: AleraNoticeSurface.maxWidth,
      child: Material(
        type: .transparency,
        child: AleraNoticeSurface(
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: <Widget>[
              Row(
                crossAxisAlignment: .start,
                children: <Widget>[
                  Icon(icon, size: 16, color: iconColor),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxHeight: _maxTextHeight,
                      ),
                      child: SingleChildScrollView(
                        child: Semantics(
                          liveRegion: true,
                          child: Column(
                            crossAxisAlignment: .start,
                            children: <Widget>[
                              Text(
                                message,
                                style: theme.bodyMedium?.copyWith(
                                  color: AleraTokens.foreground,
                                ),
                              ),
                              if (detail != null) ...<Widget>[
                                const SizedBox(height: AleraTokens.space4),
                                Text(
                                  detail,
                                  style: theme.bodySmall?.copyWith(
                                    color: AleraTokens.foregroundMuted,
                                  ),
                                ),
                              ],
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
              if (busy) ...<Widget>[
                const SizedBox(height: AleraTokens.space8),
                LinearProgressIndicator(value: progress),
              ],
              if (actions.isNotEmpty) ...<Widget>[
                const SizedBox(height: AleraTokens.space8),
                Wrap(
                  alignment: .end,
                  spacing: AleraTokens.space8,
                  runSpacing: AleraTokens.space8,
                  children: actions,
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
