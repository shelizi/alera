import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

/// A title with its details and controls, which move below it in a narrow
/// window.
class const ExternalRow({
  super.key,
  required final String title,
  final List<Widget> details = const <Widget>[],
  final List<Widget> controls = const <Widget>[],
}) extends StatelessWidget {
  static const double _narrowBelow = 560;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final text = Column(
      crossAxisAlignment: .start,
      children: <Widget>[
        Text(
          title,
          style: theme.textTheme.bodyMedium?.copyWith(
            color: AleraTokens.foreground,
            fontWeight: .w500,
          ),
        ),
        for (final detail in details)
          Padding(
            padding: const EdgeInsets.only(top: AleraTokens.space4),
            child: detail,
          ),
      ],
    );
    final actions = Wrap(
      alignment: .end,
      crossAxisAlignment: .center,
      spacing: AleraTokens.space8,
      runSpacing: AleraTokens.space8,
      children: controls,
    );
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space16),
      child: LayoutBuilder(
        builder: (context, constraints) {
          if (controls.isEmpty) return text;
          if (constraints.maxWidth < _narrowBelow) {
            return Column(
              crossAxisAlignment: .start,
              children: <Widget>[
                text,
                const SizedBox(height: AleraTokens.space12),
                actions,
              ],
            );
          }
          return Row(
            children: <Widget>[
              Expanded(child: text),
              const SizedBox(width: AleraTokens.space16),
              ConstrainedBox(
                constraints: BoxConstraints(
                  maxWidth: constraints.maxWidth * 0.55,
                ),
                child: actions,
              ),
            ],
          );
        },
      ),
    );
  }
}

class const ExternalNote(final String text, {super.key, final Color? color})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Text(
    text,
    style: Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: color ?? AleraTokens.foregroundMuted),
  );
}
