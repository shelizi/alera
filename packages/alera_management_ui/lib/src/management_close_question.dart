import 'package:alera_management/alera_management.dart';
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

/// Posted by the Host after switching an assignment's model or effort.
final _modelChange = RegExp(
  r'^Model change for (.+?): '
  r'(model [^,()]+(?:, effort [^,()]+)?|effort [^,()]+) '
  r'\((confirmed|sent, unconfirmed|saved for next start|failed: .+)\)\.$',
);

/// What the Host asks before it creates a Bot, and what it writes afterwards.
/// Only the first line, because the purpose follows the question.
final _botCreation = RegExp(
  r'^(?:(Create Bot) "(.+)"\?|Bot "(.+)" was created\.'
  r'|Bot creation for "(.+)" was cancelled\.)$',
);

String? _botCreationNotice(BuildContext context, String text) {
  final first = text.split('\n').first;
  final matched = _botCreation.firstMatch(first.trimRight());
  if (matched == null) return null;
  final source = matched[1] != null
      ? 'Create Bot "{name}"?'
      : matched[3] != null
      ? 'Bot "{name}" was created.'
      : 'Bot creation for "{name}" was cancelled.';
  final name = matched[2] ?? matched[3] ?? matched[4];
  return managementText(context, source, {'name': name}) +
      text.substring(first.length);
}

/// What stands before own words in the answer to a question card, as the Host
/// stored it. The Agent reads it so; only what is shown is translated.
final _ownAnswer = RegExp(r'(?<![^ \n])Other \(typed by the user\): ');

String managementOwnAnswerWords(BuildContext context, String text) =>
    text.replaceAll(_ownAnswer, '${managementText(context, 'Other')}: ');

/// [managementOwnAnswerWords] with the places a search found, counted in code
/// points, moved along. A place inside what was replaced marks the whole word.
({String text, List<(int, int)> matches}) managementOwnAnswerSearch(
  BuildContext context,
  String text,
  List<(int, int)> matches,
) {
  final word = managementText(context, 'Other');
  final starts = <int>[];
  var stored = 0;
  for (final found in _ownAnswer.allMatches(text)) {
    stored = found.end - found.start;
    starts.add(text.substring(0, found.start).runes.length);
  }
  final added = '$word: '.runes.length - stored;
  int moved(int place, {required bool end}) {
    var shift = 0;
    for (final start in starts) {
      if (place <= start) break;
      if (place < start + stored) {
        return start + shift + (end ? word.runes.length : 0);
      }
      shift += added;
    }
    return place + shift;
  }

  return (
    text: managementOwnAnswerWords(context, text),
    matches: [
      for (final (start, end) in matches)
        (moved(start, end: false), moved(end, end: true)),
    ],
  );
}

/// The choice a confirmation card sent for the user, in the language of the
/// app. Null for anything else, so words anyone typed stay as they are.
String? managementCardChoiceWords(
  BuildContext context,
  Iterable<ManagementRoomMessage> messages,
  String? answerId,
  String text,
) {
  final choice = text.trim();
  if (answerId == null || (choice != 'Agree' && choice != "Don't")) return null;
  final asked = managementRoomQuestionForCardAnswer(
    messages,
    answerId,
  )?.question;
  return asked != null && asked.isConfirmation
      ? managementText(context, choice)
      : null;
}

/// What the Host wrote into a message, in the language of the app. The words
/// of anyone else stay as they are.
String managementHostWords(BuildContext context, String said) {
  final text = managementOwnAnswerWords(context, said);
  final reason = text.split('\n').first;
  if (const {
    'The lead switched because its quota ran out.',
    'The lead started a new conversation.',
    'The lead returned to its first choice after quota recovery.',
    'No lead Agent is available. Messages are queued until quota recovers.',
    'This Bot could not get the new tools of Alera. It goes on in the same conversation with its earlier ones.',
    'The other computer could not start the Agent.',
    'The task text cannot be given to this Agent.',
    'This Bot lost its Alera tools during an update. Its program is started again when it is idle and continues the same conversation.',
  }.contains(reason)) {
    return managementText(context, reason) + text.substring(reason.length);
  }
  if (text.trim() == _noAnswer) {
    return managementText(context, _noAnswer);
  }
  final changed = _modelChangeNotice(context, text);
  if (changed != null) return changed;
  for (final (pattern, template, name) in _otherComputer) {
    if (pattern.firstMatch(text) case final match?) {
      return managementText(context, template, {name: match[1]!});
    }
  }
  return managementCloseQuestion(context, text);
}

/// What the Host posts about work between two computers, with the computer or
/// the title in it.
final _otherComputer = [
  for (final (template, name) in const [
    ('The user took this work over on {host}.', 'host'),
    ('The lead of {host} takes care of this work now.', 'host'),
    ('{host} handed this work back.', 'host'),
    (
      'This work was taken over on {host}, and its Agent has been waiting there for 30 minutes. It was not handed back yet.',
      'host',
    ),
    (
      '"{title}" came from another computer and was taken over here. Its Agent has been waiting for 30 minutes. Accept the work or hand it back.',
      'title',
    ),
  ])
    (
      RegExp(
        '^${template.split('{$name}').map(RegExp.escape).join('(.+?)')}\$',
      ),
      template,
      name,
    ),
];

String? _modelChangeNotice(BuildContext context, String text) {
  final matched = _modelChange.firstMatch(text);
  if (matched == null) return null;
  final title = matched[1]!;
  final rawChanges = matched[2]!;
  final rawOutcome = matched[3]!;
  final changes = rawChanges
      .split(', ')
      .map((part) {
        if (part.startsWith('model ')) {
          return managementText(context, 'model {model}', {
            'model': part.substring(6),
          });
        }
        if (part.startsWith('effort ')) {
          return managementText(context, 'effort {effort}', {
            'effort': part.substring(7),
          });
        }
        return part;
      })
      .join(', ');
  final outcome = rawOutcome.startsWith('failed: ')
      ? managementText(context, 'failed: {reason}', {
          'reason': rawOutcome.substring(8),
        })
      : managementText(context, rawOutcome);
  return managementText(
    context,
    'Model change for {title}: {changes} ({outcome}).',
    {'title': title, 'changes': changes, 'outcome': outcome},
  );
}

/// Posted by the Host when peer access is revoked or closed with active tasks.
final _peerStop = RegExp(
  r'^(?:(Work from other computers was turned off)|(.+?) was revoked) '
  r'while (1|(\d+)) dispatched tasks? (?:is|are) still running\. '
  r'Stop (?:it|them) or keep (?:it|them) running\?$',
);

bool managementAsksToClose(String text) =>
    _closing.hasMatch(text) || _peerStop.hasMatch(text);

/// Whether answering it agrees to an action, such as making a Bot or closing
/// an Agent. Those are never stored to be sent later.
bool managementNeedsHostNow(ManagementRoomQuestions? asked) =>
    asked != null &&
    (asked.isConfirmation ||
        asked.botCreation != null ||
        asked.items.any((item) => managementAsksToClose(item.question)));

/// The question in the language of the app. Anything else stays as it is.
String managementCloseQuestion(BuildContext context, String text) {
  final creation = _botCreationNotice(context, text);
  if (creation != null) return creation;
  final peer = _peerStop.firstMatch(text);
  if (peer != null) {
    final turnedOff = peer[1] != null;
    final single = peer[3] == '1';
    if (turnedOff) {
      return managementText(
        context,
        single
            ? 'Work from other computers was turned off while 1 dispatched task is still running. Stop it or keep it running?'
            : 'Work from other computers was turned off while {count} dispatched tasks are still running. Stop them or keep them running?',
        {'count': peer[4]},
      );
    }
    return managementText(
      context,
      single
          ? '{name} was revoked while 1 dispatched task is still running. Stop it or keep it running?'
          : '{name} was revoked while {count} dispatched tasks are still running. Stop them or keep them running?',
      {'name': peer[2], 'count': peer[4]},
    );
  }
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
