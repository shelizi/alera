import 'package:flutter/widgets.dart';

import 'management_localizations.dart';

/// What the Host asks before it closes an Agent for the lead, in the words of
/// `question` in its `room_closing.rs`.
final _closing = RegExp(
  r'^Close (.+?)(?: "(.*)")?\?'
  r'(?: (It is still working\.|It waits for an answer in its Terminal\.))?'
  r'(?: (?:Its worktree has (\d+) changes? that (?:is|are) not committed\.'
  r'|(Git could not tell whether its worktree has open changes\.)))?$',
);

/// Posted by the Host for a lead whose turn ended without words.
const _noAnswer = 'This turn ended without an answer.';

/// What the Host wrote into a message, in the language of the app. The words
/// of anyone else stay as they are.
String managementHostWords(BuildContext context, String text) {
  final reason = text.split('\n').first;
  if (const {
    'The lead switched because its quota ran out.',
    'The lead returned to its first choice after quota recovery.',
    'No lead Agent is available. Messages are queued until quota recovers.',
  }.contains(reason)) {
    return managementText(context, reason) + text.substring(reason.length);
  }
  return text.trim() == _noAnswer
      ? managementText(context, _noAnswer)
      : managementCloseQuestion(context, text);
}

bool managementAsksToClose(String text) => _closing.hasMatch(text);

/// The question in the language of the app. Anything else stays as it is.
String managementCloseQuestion(BuildContext context, String text) {
  final asked = _closing.firstMatch(text);
  if (asked == null) return text;
  final title = asked[2];
  return [
    managementText(
      context,
      title == null ? 'Close {name}?' : 'Close {name} "{title}"?',
      {'name': asked[1], 'title': title},
    ),
    if (asked[3] case final state?) managementText(context, state),
    if (asked[4] case final count?)
      managementText(
        context,
        'Its worktree has {count} changes that are not committed.',
        {'count': count},
      ),
    if (asked[5] case final unknown?) managementText(context, unknown),
  ].join(' ');
}
