import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_approval_frame.dart';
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
    this.heading,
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

  /// Who asks, where the chat does not say it.
  final String? heading;

  /// Null cancels the request.
  final ValueChanged<String?> onAnswer;

  Object? get _call => review['toolCall'];
  late final String _details = _call == null
      ? ''
      : const JsonEncoder.withIndent('  ').convert(_call);

  /// Only what can be read in full may be allowed.
  late final bool _fits = _details.length <= 65536;

  late final Set<String> _selectable = review['selectableOptionIds'] is List
      ? (review['selectableOptionIds'] as List).whereType<String>().toSet()
      : const {};

  /// Why an answer is off and what to do about it, if one is.
  String? get _problem {
    if (!_fits || review['reason'] == 'tooLarge') {
      return 'The request is too long to show, so allowing is off. Reject or cancel it, then ask the Agent for a smaller step.';
    }
    final options = params['options'] is List
        ? (params['options']! as List).whereType<Map>()
        : const <Map>[];
    return switch (review['reason']) {
      'ready' => null,
      'invalidOptions' => 'Alera does not know some of these answers, so they are off. Pick another one or cancel.',
      'incompleteToolDetails'
          when options.any(
            (option) =>
                option['kind'] == 'allow_once' &&
                _selectable.contains(option['optionId']),
          ) =>
        'The Agent sent only part of the details. Read them before allowing once. Allowing for good is off.',
      'incompleteToolDetails' => 'The details are incomplete, so allowing is off. Reject or cancel, then ask the Agent to try again.',
      _ => 'The details changed or do not match, so allowing is off. Reject or cancel, then ask the Agent to try again.',
    };
  }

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
    final fits = widget._fits;
    final problem = widget._problem;
    final open = _open ?? widget.review['reason'] != 'ready';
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
    final style = ManagementApprovalFrame.button(context, touch: widget.touch);
    Widget answer(int index) {
      final option = options[index];
      final onPressed =
          !widget.enabled ||
              widget.submitted ||
              // Rejecting needs no details.
              (!fits && '${option['kind']}'.startsWith('allow')) ||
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

    return ManagementApprovalFrame(
      key: const ValueKey('management-permission'),
      heading: widget.heading == null
          ? ManagementText('Agent permission request', style: muted)
          : Text(widget.heading!, style: muted),
      trailing: IconButton(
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
      request: [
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
        if (problem != null)
          ManagementText(problem, style: muted?.copyWith(color: colors.error)),
        if (widget._details.isNotEmpty) ...[
          ManagementTranscriptLine(
            label: managementText(
              context,
              fits
                  ? 'Request details'
                  : 'Request details truncated; cancel this request',
            ),
            touch: widget.touch,
            open: open,
            onTap: () => setState(() => _open = !open),
          ),
          if (open)
            SelectableText(
              fits ? widget._details : widget._details.substring(0, 65536),
              style: theme.textTheme.bodySmall?.copyWith(
                fontFamily: 'JetBrains Mono',
              ),
            ),
        ],
      ],
      answers: [for (var i = 0; i < options.length; i++) answer(i)],
    );
  }
}
