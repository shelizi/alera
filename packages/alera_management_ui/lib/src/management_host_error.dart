import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// A sentence of the Host that has its own words with a next step here.
typedef ManagementHostErrorWords = (String, Map<String, Object?>);

/// Null where the Host's own sentence is shown, which the catalog may know.
ManagementHostErrorWords? managementHostErrorWords(String error) {
  for (final (pattern, names, words) in _known) {
    final match = pattern.firstMatch(error);
    if (match != null) {
      return (
        words,
        <String, Object?>{
          for (var index = 0; index < names.length; index++)
            names[index]: match.group(index + 1),
        },
      );
    }
  }
  return null;
}

final List<(RegExp, List<String>, String)> _known = [
  (
    RegExp(r'^The program (\S+) was not found on this computer\.$'),
    ['program'],
    '{program} was not found on this computer. Install it, then try again.',
  ),
  (
    RegExp(r'^(\S+) (\S+) is too old\. Version (\S+) or newer is needed\.$'),
    ['program', 'found', 'needed'],
    '{program} {found} is too old. Update it to {needed} or newer, then try again.',
  ),
  (
    RegExp(r'^(\S+) did not say its version in time\.$'),
    ['program'],
    '{program} did not say its version in time. Try again in a moment.',
  ),
  (
    RegExp(r'^(\S+) does not start\.$'),
    ['program'],
    '{program} does not start. Install it again, then try again.',
  ),
  (
    RegExp(
      r'^(Management agent stopped unexpectedly|Management Agent did not become ready)$',
    ),
    [],
    'The Agent stopped before it was ready. Try again.',
  ),
  (
    RegExp(r'^ACP setup timed out$'),
    [],
    'The Agent did not answer in time. Try again.',
  ),
  (
    RegExp(r'^ACP (adapter|connection|protocol) '),
    [],
    'The connection to the Agent failed. Try again.',
  ),
];

/// An error of the Host in the words of the user, with what to do. What the
/// Host said stays available under Details.
class ManagementHostError extends StatefulWidget {
  const ManagementHostError(this.error, {super.key, this.style});
  final String error;
  final TextStyle? style;

  @override
  State<ManagementHostError> createState() => _ManagementHostErrorState();
}

class _ManagementHostErrorState extends State<ManagementHostError> {
  bool _details = false;

  @override
  Widget build(BuildContext context) {
    final words = managementHostErrorWords(widget.error);
    final shown = words == null
        ? managementText(context, widget.error)
        : managementText(context, words.$1, words.$2);
    // Only a reworded sentence hides what the Host said.
    if (words == null) {
      return Text(shown, style: widget.style);
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(shown, style: widget.style),
        TextButton(
          onPressed: () => setState(() => _details = !_details),
          child: const ManagementText('Details'),
        ),
        if (_details) SelectableText(widget.error, style: widget.style),
      ],
    );
  }
}
