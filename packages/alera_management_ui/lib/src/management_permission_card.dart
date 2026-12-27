import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';
import 'management_transcript_line.dart';

/// A tool call that waits for an answer. It takes the place of the composer,
/// because the turn cannot go on without it.
class ManagementPermissionCard extends StatefulWidget {
  /// Throws a [FormatException] or [TypeError] for a request it cannot show.
  ManagementPermissionCard({
    super.key,
    required ManagementJson permission,
    required this.enabled,
    required this.touch,
    required this.onAnswer,
  }) : params = managementJson(permission['params']),
       review = permission['review'] is Map
           ? managementJson(permission['review'])
           : const {},
       submitted = permission['submitted'] == true;

  final ManagementJson params;
  final ManagementJson review;
  final bool submitted;
  final bool enabled;
  final bool touch;

  /// Null cancels the request.
  final ValueChanged<String?> onAnswer;

  Object? get _call => review['toolCall'];
  late final String _details = _call == null
      ? ''
      : const JsonEncoder.withIndent('  ').convert(_call);

  /// Only what can be read in full may be allowed.
  late final bool _complete =
      review['reason'] == 'ready' &&
      _call is Map &&
      _details.isNotEmpty &&
      _details.length <= 16384;

  late final Set<String> _selectable = review['selectableOptionIds'] is List
      ? (review['selectableOptionIds'] as List).whereType<String>().toSet()
      : const {};

  @override
  State<ManagementPermissionCard> createState() =>
      _ManagementPermissionCardState();
}

class _ManagementPermissionCardState extends State<ManagementPermissionCard> {
  bool? _open;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final call = widget._call;
    final complete = widget._complete;
    final open = _open ?? !complete;
    final title = call is Map ? call['title']?.toString() : null;
    final raw = call is Map ? call['rawInput'] : null;
    final command = raw is Map
        ? switch (raw['command']) {
            final String text => text,
            final List<Object?> parts => parts.join(' '),
            _ => null,
          }
        : null;
    final options = [
      for (final option
          in widget.params['options'] is List
              ? (widget.params['options']! as List).whereType<Map>()
              : const <Map>[])
        option,
    ];
    // Allowing for good is never the suggested answer while once is offered.
    final once = options.indexWhere((option) => option['kind'] == 'allow_once');
    final first = once >= 0
        ? once
        : options.indexWhere((option) => option['kind'] == 'allow_always');
    final style = ButtonStyle(
      minimumSize: WidgetStatePropertyAll(Size(0, widget.touch ? 40 : 28)),
      padding: const WidgetStatePropertyAll(
        EdgeInsets.symmetric(horizontal: 10),
      ),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: WidgetStatePropertyAll(
        theme.textTheme.bodySmall?.copyWith(fontWeight: FontWeight.w500),
      ),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
      ),
    );
    Widget answer(int index) {
      final option = options[index];
      final onPressed =
          !widget.enabled ||
              widget.submitted ||
              !complete ||
              !widget._selectable.contains(option['optionId']) ||
              !const [
                'allow_once',
                'reject_once',
                'allow_always',
                'reject_always',
              ].contains(option['kind'])
          ? null
          : () => widget.onAnswer(option['optionId'] as String);
      final name = '${option['name']}';
      final kind = option['kind']?.toString() ?? '';
      // An answer for good says so, even where the words of the Agent do not.
      final label = Text(
        kind.endsWith('_always') && !name.toLowerCase().contains('always')
            ? '$name (${managementText(context, kind)})'
            : name,
      );
      return index == first
          ? FilledButton(onPressed: onPressed, style: style, child: label)
          : OutlinedButton(onPressed: onPressed, style: style, child: label);
    }

    return Container(
      key: const ValueKey('management-permission'),
      padding: const EdgeInsets.fromLTRB(10, 6, 6, 10),
      decoration: BoxDecoration(
        color: colors.surfaceContainerHighest,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: colors.outline),
      ),
      child: Material(
        type: MaterialType.transparency,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                const Icon(
                  Icons.gpp_maybe_outlined,
                  size: 14,
                  color: ManagementColors.waiting,
                ),
                const SizedBox(width: 6),
                Expanded(
                  child: ManagementText(
                    'Agent permission request',
                    style: muted,
                  ),
                ),
                IconButton(
                  tooltip: managementText(context, 'Cancel'),
                  onPressed: !widget.enabled || widget.submitted
                      ? null
                      : () => widget.onAnswer(null),
                  iconSize: 14,
                  padding: EdgeInsets.zero,
                  constraints: BoxConstraints.tightFor(
                    width: widget.touch ? 40 : 24,
                    height: widget.touch ? 40 : 24,
                  ),
                  style: IconButton.styleFrom(
                    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  ),
                  icon: const Icon(Icons.close),
                ),
              ],
            ),
            Flexible(
              child: SingleChildScrollView(
                primary: false,
                padding: const EdgeInsets.only(left: 20, right: 4, bottom: 8),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (call is Map)
                      SelectableText(
                        title ?? managementText(context, 'Tool operation'),
                        style: managementBody(context)
                            .copyWith(fontWeight: FontWeight.w500),
                      ),
                    if (command != null && command != title)
                      Padding(
                        padding: const EdgeInsets.only(top: 4),
                        child: SelectableText(
                          command,
                          style: theme.textTheme.bodySmall?.copyWith(
                            fontFamily: 'JetBrains Mono',
                          ),
                        ),
                      ),
                    if (widget.review['source'] == 'sameTurnToolUpdate')
                      ManagementText(
                        'Details matched to this turn’s tool call.',
                        style: muted,
                      ),
                    if (!complete)
                      ManagementText(
                        'Incomplete or changed review. Cancel this permission.',
                        style: muted?.copyWith(color: colors.error),
                      ),
                    if (widget._details.isNotEmpty) ...[
                      ManagementTranscriptLine(
                        label: managementText(
                          context,
                          complete ? 'Request details' : 'Request details truncated; cancel this request',
                        ),
                        touch: widget.touch,
                        open: open,
                        onTap: () => setState(() => _open = !open),
                      ),
                      if (open)
                        SelectableText(
                          widget._details.length <= 16384
                              ? widget._details
                              : widget._details.substring(0, 16384),
                          style: theme.textTheme.bodySmall?.copyWith(
                            fontFamily: 'JetBrains Mono',
                          ),
                        ),
                    ],
                  ],
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.only(left: 20),
              child: Wrap(
                spacing: 6,
                runSpacing: 6,
                children: [for (var i = 0; i < options.length; i++) answer(i)],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
