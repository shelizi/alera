import 'dart:convert';

import 'management_room.dart';
import 'management_session_cache.dart';

/// What the Host takes in one message for a Bot and for a worker.
const managementBotMessageBytes = 16 * 1024;
const _workerMessageBytes = 4096;
const _messageFiles = 10;

/// The Host gets the paths of the files of a worker after the words.
const _pathBytes = 320;

String _group(ManagementRoomOutgoing message) => jsonEncode([
  message.projectId,
  message.workspaceId,
  message.target?.bot,
  message.target?.id,
  [for (final also in message.alsoTo) also.id],
  message.replyTo,
]);

bool _fits(ManagementRoomOutgoing first, String text, int files) {
  if (files > _messageFiles) return false;
  final worker = first.target?.bot == false;
  final most = worker
      ? _workerMessageBytes - (files == 0 ? 0 : 32 + files * _pathBytes)
      : managementBotMessageBytes;
  return utf8.encode(text).length <= most;
}

/// Whether the Host would take [message] with [text] as its words.
bool managementWaitingTakes(ManagementRoomOutgoing message, String text) =>
    _fits(message, text, message.attachments.length);

/// [waiting] with what may go out together made into one message, in the order
/// in which it was written. Only neighbours for the same readers, project and
/// answered message are joined, so nothing overtakes anything. A joined one
/// gets an ID of its own from [newId]; one that stays alone keeps its ID.
List<ManagementRoomOutgoing> managementMergeWaiting(
  List<ManagementRoomOutgoing> waiting,
  String Function() newId,
) {
  final merged = <ManagementRoomOutgoing>[];
  var together = <ManagementRoomOutgoing>[];
  void close() {
    if (together.isEmpty) return;
    final first = together.first;
    merged.add(
      together.length == 1
          ? first
          : (ManagementRoomOutgoing(
                id: newId(),
                text: together.map((message) => message.text).join('\n\n'),
                projectId: first.projectId,
                workspaceId: first.workspaceId,
                target: first.target,
                alsoTo: first.alsoTo,
                replyTo: first.replyTo,
                quote: first.quote,
                choice: together.last.choice,
                attachments: [
                  for (final message in together) ...message.attachments,
                ],
                sentAt: together.last.sentAt,
              )
              ..waiting = true
              ..joined = [
                for (final message in together) ...[
                  message.id,
                  ...message.joined,
                ],
              ]),
    );
    together = [];
  }

  for (final message in waiting) {
    if (together.isNotEmpty &&
        (_group(together.first) != _group(message) ||
            !_fits(
              together.first,
              [...together, message].map((each) => each.text).join('\n\n'),
              [
                ...together,
                message,
              ].fold(0, (files, each) => files + each.attachments.length),
            ))) {
      close();
    }
    together.add(message);
  }
  close();
  return merged;
}

/// An answer to a question that was sent while the Host was unreachable. It is
/// never joined with messages, and is only sent while its question is open.
typedef ManagementWaitingAnswer = ({
  String id,
  String questionId,
  List<List<int>> choices,
  List<String?> own,
});

ManagementJson _target(ManagementRoomTarget target) => {
  'bot': target.bot,
  'id': target.id,
  'name': target.name,
};

ManagementRoomTarget? _readTarget(Object? json) => switch (json) {
  {'bot': final bool bot, 'id': final String id, 'name': final String name} => (
    bot: bot,
    id: id,
    name: name,
  ),
  _ => null,
};

/// What is kept over a restart of the app. Messages that start an Agent or join
/// one are not: those need the Host at the time they are asked for.
String managementEncodeWaiting(
  String owner,
  List<ManagementRoomOutgoing> messages, [
  Iterable<ManagementWaitingAnswer> answers = const [],
]) => jsonEncode({
  'owner': owner,
  'answers': [
    for (final answer in answers)
      {
        'id': answer.id,
        'questionId': answer.questionId,
        'choices': answer.choices,
        'own': answer.own,
      },
  ],
  'messages': [
    for (final message in messages)
      if (message.isPlain)
        {
          'id': message.id,
          'text': message.text,
          'projectId': message.projectId,
          'workspaceId': ?message.workspaceId,
          if (message.target case final target?) 'target': _target(target),
          'alsoTo': [for (final also in message.alsoTo) _target(also)],
          'replyTo': ?message.replyTo,
          if (message.quote case final quote?)
            'quote': {'author': quote.author, 'text': quote.text},
          'files': [
            for (final file in message.attachments)
              {
                'name': file.name,
                'id': ?file.id,
                'path': ?file.path,
                'image': file.image,
                if (!file.ready)
                  if (file.bytes case final bytes?)
                    'bytes': base64Encode(bytes),
              },
          ],
          'sentAt': message.sentAt.toIso8601String(),
          'waiting': message.waiting,
          'unconfirmed': message.unconfirmed,
          'problem': ?message.problem,
        },
  ],
});

/// Thrown by a store that kept the words, but had no room for the files.
class ManagementFilesNotKept implements Exception {}

/// [saved] without the contents of files that are not on the Host yet.
String managementWaitingWithoutFiles(String saved) {
  final json = managementJson(jsonDecode(saved));
  return jsonEncode({
    ...json,
    'messages': [
      for (final message in managementItems(json['messages']))
        {
          ...message,
          'files': [
            for (final file in managementItems(message['files']))
              {...file}..remove('bytes'),
          ],
        },
    ],
  });
}

/// A file of which neither the contents nor a place was kept.
bool _lostFile(ManagementJson file) =>
    file['id'] == null && file['path'] == null && file['bytes'] == null;

/// Such a message stays until the user decides, or it would arrive incomplete.
ManagementRoomOutgoing _withoutLost(
  ManagementRoomOutgoing message,
  ManagementJson item,
) => managementItems(item['files']).any(_lostFile)
    ? (message
        ..waiting = false
        ..unconfirmed = false
        ..problem =
            'The files of this message could not be kept. Retry sends it without them.')
    : message;

/// Nothing when it belongs to someone else or cannot be read.
List<ManagementRoomOutgoing> managementDecodeWaiting(
  String owner,
  String? saved,
) {
  if (saved == null) return const [];
  try {
    final json = managementJson(jsonDecode(saved));
    if (json['owner'] != owner) return const [];
    return [
      for (final item in managementItems(json['messages']))
        _withoutLost(
          ManagementRoomOutgoing(
              id: item['id'] as String,
              text: item['text'] as String,
              projectId: item['projectId'] as String,
              workspaceId: item['workspaceId'] as String?,
              target: _readTarget(item['target']),
              alsoTo: [
                for (final also in managementItems(item['alsoTo']))
                  ?_readTarget(also),
              ],
              replyTo: item['replyTo'] as String?,
              quote: switch (item['quote']) {
                {'author': final String author, 'text': final String text} => (
                  author: author,
                  text: text,
                ),
                _ => null,
              },
              attachments: [
                for (final file in managementItems(item['files']))
                  if (!_lostFile(file))
                    ManagementAttachment(
                      name: file['name'] as String,
                      id: file['id'] as String?,
                      path: file['path'] as String?,
                      image: file['image'] == true,
                      bytes: switch (file['bytes']) {
                        final String bytes => base64Decode(bytes),
                        _ => null,
                      },
                    ),
              ],
              sentAt: DateTime.parse(item['sentAt'] as String),
            )
            ..waiting = item['waiting'] == true
            ..unconfirmed = item['unconfirmed'] == true
            ..problem = item['problem'] as String?,
          item,
        ),
    ];
  } on Object {
    return const [];
  }
}

/// Nothing when they belong to someone else or cannot be read.
List<ManagementWaitingAnswer> managementDecodeWaitingAnswers(
  String owner,
  String? saved,
) {
  if (saved == null) return const [];
  try {
    final json = managementJson(jsonDecode(saved));
    if (json['owner'] != owner) return const [];
    return [
      for (final item in managementItems(json['answers']))
        (
          id: item['id'] as String,
          questionId: item['questionId'] as String,
          choices: [
            for (final chosen in item['choices'] as List<Object?>)
              [...(chosen as List<Object?>).cast<int>()],
          ],
          own: [...(item['own'] as List<Object?>).cast<String?>()],
        ),
    ];
  } on Object {
    return const [];
  }
}
