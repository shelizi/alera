import 'management_agent_renewal.dart';
import 'management_file_link.dart';
import 'management_question_agent.dart';
import 'management_fresh_chat.dart';
import 'management_agent_client.dart';
import 'management_assignment.dart';
import 'management_cache.dart';
import 'management_editor_context.dart';
import 'management_handoff.dart';
import 'management_host_notice.dart';
import 'management_lead_approval.dart';
import 'management_lead_todo.dart';
import 'management_remote_work.dart';
import 'management_review.dart';
import 'management_room_agent.dart';
import 'management_room_outbound.dart';
import 'management_room_question_state.dart';
import 'management_room_updates.dart';

enum ManagementRoomAuthor { user, bot, worker }

enum ManagementRoomDelivery {
  queued,
  sending,
  answering,
  delivered,
  answered,
  failed,
  interrupted,
  uncertain,
  cancelled,

  /// Reported by a newer Host.
  unknown,
}

/// How far taking back a message came.
enum ManagementRoomTakeBack { requested, delivered, failed }

/// Who gets a message: a Bot, or the worker of an assignment.
typedef ManagementRoomTarget = ({bool bot, String id, String name});

/// An Agent that can start, or a worktree to start it in.
typedef ManagementRoomStartAgent = ({
  String id,
  String name,
  String agentType,

  /// The user made this profile. Otherwise it is the plain Agent.
  bool saved,

  /// An older Host takes neither a model nor a thinking level.
  bool choosesModel,
  List<String> efforts,
});

/// What a new Agent starts with instead of what its profile says.
typedef ManagementWorkerChoice = ({String? model, String? effort});

/// [efforts] is null when the Agent does not tell which levels the model takes.
typedef ManagementAgentModel = ({
  String id,
  String name,
  List<String>? efforts,
});

/// Without [complete] the Agent may have more models.
typedef ManagementAgentModels = ({
  List<ManagementAgentModel> models,
  bool complete,
  bool choosesModel,
  List<String> efforts,
  String? problem,
});

List<String> _texts(Object? value) => [
  if (value is List)
    for (final item in value)
      if (item is String) item,
];

/// What an Agent can be started with, as a Host answers it.
ManagementAgentModels managementAgentModels(ManagementJson answer) {
  return (
    models: [
      for (final item in managementItems(answer['models']))
        if (item['id'] case final String id)
          (
            id: id,
            name: item['name'] as String? ?? id,
            efforts: item['efforts'] is List ? _texts(item['efforts']) : null,
          ),
    ],
    complete: answer['complete'] == true,
    choosesModel: answer['choosesModel'] == true,
    efforts: _texts(answer['efforts']),
    problem: _problem(answer),
  );
}

typedef ManagementRoomStartWorktree = ({
  String id,
  String name,
  String projectId,
  bool busy,
});

typedef ManagementRoomOption = ({String label, String description});
typedef ManagementRoomQuestion = ({
  String question,
  bool multiple,
  List<ManagementRoomOption> options,
});

final class ManagementRoomBotCreationPreview {
  const ManagementRoomBotCreationPreview({
    required this.name,
    required this.purpose,
    required this.avatar,
    required this.provider,
    this.model,
    this.effort,
  });

  final String name;
  final String purpose;
  final String avatar;
  final String provider;
  final String? model;
  final String? effort;

  static ManagementRoomBotCreationPreview? fromJson(Object? json) {
    if (json is! Map ||
        json['name'] is! String ||
        json['purpose'] is! String ||
        json['avatar'] is! String ||
        json['provider'] is! String ||
        (json['model'] != null && json['model'] is! String) ||
        (json['effort'] != null && json['effort'] is! String)) {
      return null;
    }
    return ManagementRoomBotCreationPreview(
      name: json['name'] as String,
      purpose: json['purpose'] as String,
      avatar: json['avatar'] as String,
      provider: json['provider'] as String,
      model: json['model'] as String?,
      effort: json['effort'] as String?,
    );
  }
}

/// What is chosen so far for a [ManagementRoomQuestions], and which question is
/// on screen. The page after the last one shows all answers.
class ManagementRoomChoices {
  ManagementRoomChoices(int questions)
    : chosen = [for (var at = 0; at < questions; at++) <int>{}],
      other = List.filled(questions, false),
      own = List.filled(questions, '');

  final List<Set<int>> chosen;

  /// Whether the user answers a question in own words, and those words. They
  /// stay when another choice is tried in between.
  final List<bool> other;
  final List<String> own;
  int page = 0;
}

/// The choices a Bot or a worker offers. The text of the message says the same.
class ManagementRoomQuestions {
  const ManagementRoomQuestions({
    required this.items,
    this.answers,
    this.own,
    this.affects,
    this.details,
    this.botCreation,
    this.ended,
    this.answeredBy,
    this.open = false,
    this.hostState,
    this.hostConfirmation,
    this.agent,
  });

  /// Nothing unless all of it can be shown, so the text is shown instead.
  static ManagementRoomQuestions? fromJson(Object? json) {
    if (json is! Map || json['items'] is! List) return null;
    final items = <ManagementRoomQuestion>[];
    for (final item in managementItems(json['items'])) {
      if (item case {
        'question': final String question,
        'options': final List<Object?> options,
      }) {
        items.add((
          question: question,
          multiple: item['multiple'] == true,
          options: [
            for (final option in managementItems(options))
              (
                label: option['label'] as String? ?? '',
                description: option['description'] as String? ?? '',
              ),
          ],
        ));
      } else {
        return null;
      }
    }
    final answers = json['answers'];
    final own = json['own'];
    final confirm = json['confirm'];
    final rawBotCreation = confirm is Map ? confirm['botCreation'] : null;
    final botCreation = ManagementRoomBotCreationPreview.fromJson(
      rawBotCreation,
    );
    if (rawBotCreation != null && botCreation == null) return null;
    final agent = ManagementQuestionAgent.fromJson(json['agent']);
    // Words that cannot be shown completely are never offered to be sent.
    if (json['agent'] != null && agent == null) return null;
    return ManagementRoomQuestions(
      agent: agent,
      items: items,
      answers: answers is List && answers.length == items.length
          ? [
              for (final chosen in answers)
                {...(chosen as List<Object?>).whereType<int>()},
            ]
          : null,
      own: own is List && own.length == items.length
          ? [for (final text in own) text is String ? text : null]
          : null,
      affects: switch (json['confirm']) {
        {'affects': final String affects} => affects,
        _ => null,
      },
      details: switch (json['details']) {
        final String details when details.trim().isNotEmpty => details,
        _ => null,
      },
      botCreation: botCreation,
      ended: switch (json['ended']) {
        final Map<Object?, Object?> ended => (
          how: ManagementRoomQuestionEnd.values
              .where((how) => how.name == ended['how'])
              .firstOrNull,
          reason: ended['reason'] as String?,
          by: ended['by'] as String?,
        ),
        _ => null,
      },
      answeredBy: switch (json['answeredBy']) {
        {'id': final String id} && final Map<Object?, Object?> by => (
          id: id,
          text: switch (by['text']) {
            final String text => managementWordsOnly(text),
            _ => null,
          },
        ),
        _ => null,
      },
      open: json['open'] == true,
      hostState: ManagementRoomQuestionState.values
          .where((state) => state.name == json['state'])
          .firstOrNull,
      hostConfirmation: switch (json['confirmation']) {
        final bool confirmation => confirmation,
        _ => null,
      },
    );
  }

  final List<ManagementRoomQuestion> items;

  /// The Agent in a Terminal that this card is about.
  final ManagementQuestionAgent? agent;

  /// The chosen positions of each question.
  final List<Set<int>>? answers;

  /// What the user wrote for each question, or null.
  final List<String?>? own;

  /// What agreeing to it changes. Null unless it only asks to agree.
  final String? affects;

  /// What the user needs to know to decide. The text of the message has it
  /// before the question.
  final String? details;

  /// Frozen Host draft requiring the Bot preview action RPC.
  final ManagementRoomBotCreationPreview? botCreation;

  /// Why nobody has to answer it any more.
  final ManagementRoomQuestionEnded? ended;

  /// The stored answer message. Only a reply typed outside the card has text.
  /// Card answers have an ID but no text here, because their content is already
  /// represented by [answers] and [own]. An older Host does not tell.
  final ManagementRoomAnsweredBy? answeredBy;
  final bool open;

  /// The exact stored message sent by this card, when it is known.
  String? get cardAnswerId => answers == null ? null : answeredBy?.id;

  /// Null from an older Host.
  final ManagementRoomQuestionState? hostState;
  final bool? hostConfirmation;

  ManagementRoomQuestionState get state =>
      hostState ?? ManagementRoomQuestionState.of(this);

  /// Whether it waits for the user.
  bool get waits => state == ManagementRoomQuestionState.waiting;

  /// Whether the user answered it, with its card or in words.
  bool get answered => state == ManagementRoomQuestionState.answered;

  /// One question with the two choices of the Host, to agree or not.
  bool get isConfirmation =>
      hostConfirmation ??
      affects != null && items.length == 1 && items.first.options.length == 2;
}

/// [text] is how a reply outside the card begins. It is null for a card answer
/// and when the message was deleted.
typedef ManagementRoomAnsweredBy = ({String id, String? text});

enum ManagementRoomQuestionEnd { withdrawn, notNeeded, replaced, terminal }

/// [by] is the Bot that withdrew it. A newer Host may know other reasons.
typedef ManagementRoomQuestionEnded = ({
  ManagementRoomQuestionEnd? how,
  String? reason,
  String? by,
});

/// A Bot that cannot go on until the user approves something in its own chat.
typedef ManagementRoomWaitingBot = ({
  String id,

  /// Whether it proposes a change of Alera itself.
  bool proposal,
  String botId,
  String name,
  String chatId,

  /// Left out for a phone.
  String title,
});

/// What the work of an Agent changed when it reported.
class ManagementRoomChanges {
  const ManagementRoomChanges(this.files, {this.more = 0, this.shared = false});

  static ManagementRoomChanges? fromJson(Object? json) {
    if (json is! Map) return null;
    final files = ManagementFileChange.listFrom(json['files'], limit: 50);
    return files.isEmpty
        ? null
        : ManagementRoomChanges(
            files,
            more: json['more'] as int? ?? 0,
            shared: json['shared'] == true,
          );
  }

  final List<ManagementFileChange> files;

  /// Files that are not listed.
  final int more;

  /// Another Agent worked in the same worktree meanwhile.
  final bool shared;
}

/// One entry in the group chat.
/// What a message waits for that another one refers to.
enum ManagementRoomCitationState {
  /// A question without an answer.
  asks,

  /// Finished work of the user that is not marked as done.
  reported,

  /// Finished work that its Bot checks. The user has nothing to do.
  checking,

  /// It is not stored any more.
  gone,
}

/// Another message that one refers to with a link: who wrote it and how it
/// begins.
typedef ManagementRoomCitation = ({
  ManagementRoomCitationState? state,
  String author,
  String text,
});

/// What became of a message at one of the Bots it was for.
typedef ManagementRoomSent = ({
  ManagementRoomTarget target,
  ManagementRoomDelivery? delivery,
  String? problem,
  ManagementRoomTakeBack? takenBack,
});

/// The problem of a message in this app's own sentence for its code.
String? _problem(Map<Object?, Object?> json) => switch (json['problem']) {
  final String sent => managementHostSentence(json['problemNotice'], sent),
  _ => null,
};

class ManagementRoomMessage {
  const ManagementRoomMessage({
    required this.sequence,
    required this.id,
    required this.projectId,
    required this.author,
    required this.authorName,
    required this.text,
    this.editorContext,
    this.workspaceId,
    this.authorId,
    this.replyTo,
    this.event,
    this.assignmentId,
    this.workTitle,
    this.target,
    this.targets = const [],
    this.delivery,
    this.problem,
    this.createdAt,
    this.quote,
    this.alsoAnswers = const [],
    this.question,
    this.attachments = const [],
    this.namedFiles = const [],
    this.fileLinks = const [],
    this.changes,
    this.held = false,
    this.takenBack,
    this.hostOutbound,
    this.wakes,
    this.externalAgent = false,
    this.terminal,
    this.shows,
    this.handoff,
    this.citations = const {},
    this.searchMatches = const [],
    this.from,
    this.peerFiles,
    this.remoteAt,
    this.whileAway = false,
  });

  /// Without [editorContext].
  final ManagementEditorContext? editorContext;

  static ManagementRoomMessage? fromJson(ManagementJson json) {
    final target = json['target'];
    final quote = json['quote'];
    final author = ManagementRoomAuthor.values
        .where((author) => author.name == json['author'])
        .firstOrNull;
    if (json
        case {
          'sequence': final int sequence,
          'id': final String id,
          'projectId': final String project,
          'text': final String text,
        }
        when author != null) {
      final parts = author == ManagementRoomAuthor.user
          ? managementSplitEditorContext(text)
          : (words: text, context: null);
      // A search may have found something in what was set apart.
      final length = parts.context == null ? null : parts.words.runes.length;
      return ManagementRoomMessage(
        sequence: sequence,
        id: id,
        projectId: project,
        author: author,
        authorName: json['authorName'] as String? ?? '',
        text: parts.words,
        editorContext: parts.context,
        searchMatches: [
          if (json['searchMatches'] case final List<Object?> ranges)
            for (final range in ranges)
              if (range is List &&
                  range.length == 2 &&
                  range[0] is int &&
                  range[1] is int &&
                  (length == null || (range[1] as int) <= length))
                (range[0] as int, range[1] as int),
        ],
        workspaceId: json['workspaceId'] as String?,
        authorId: json['authorId'] as String?,
        replyTo: json['replyTo'] as String?,
        event: json['event'] == null || json['wakes'] is Map
            ? null
            : ManagementAssignmentState.values.firstWhere(
                (state) => state.name == json['event'],
                orElse: () => ManagementAssignmentState.unknown,
              ),
        assignmentId: json['assignmentId'] as String?,
        workTitle: json['workTitle'] as String?,
        target: target is Map ? _target(target) : null,
        targets: [
          for (final each in managementItems(json['targets']))
            (
              target: _target(each),
              delivery: _delivery(each['delivery']),
              problem: _problem(each),
              takenBack: _takenBack(each['recall']),
            ),
        ],
        delivery: _delivery(json['delivery']),
        externalAgent: json['externalAgent'] == true,
        wakes: switch (json['wakes']) {
          {'used': final int used, 'limit': final int limit} => (
            used: used,
            limit: limit,
          ),
          _ => null,
        },
        problem: _problem(json),
        createdAt: DateTime.tryParse(json['createdAt'] as String? ?? ''),
        quote: quote is Map
            ? (
                author: quote['authorName'] as String? ?? '',
                text: managementWordsOnly(quote['text'] as String? ?? ''),
              )
            : null,
        alsoAnswers: [
          for (final each in managementItems(json['alsoAnswers']))
            if (each case {'messageId': final String id})
              (
                id: id,
                author: each['authorName'] as String? ?? '',
                text: managementWordsOnly(each['text'] as String? ?? ''),
              ),
        ],
        question: ManagementRoomQuestions.fromJson(json['question']),
        attachments: ManagementAttachment.listFrom(
          json['attachments'],
          messageId: json['id'] as String?,
        ),
        namedFiles: ManagementAttachment.listFrom(
          json['namedFiles'],
          messageId: json['id'] as String?,
        ),
        fileLinks: ManagementFileLink.listFrom(
          json['fileLinks'],
          messageId: json['id'] as String?,
        ),
        changes: ManagementRoomChanges.fromJson(json['changes']),
        terminal: _terminal(json['opensTerminal']),
        shows: ManagementReviewTarget.fromJson(json['showsWorktree']),
        handoff: ManagementRoomHandoff.fromJson(json['handoff']),
        held: json['heldUntil'] != null,
        citations: _citations(json['citations']),
        takenBack: _takenBack(json['recall']),
        hostOutbound: ManagementRoomOutbound.fromJson(json['outbound']),
        from: json['from'] as String?,
        remoteAt: DateTime.tryParse(json['remoteAt']?.toString() ?? ''),
        whileAway: json['whileAway'] == true,
        peerFiles: ManagementRemoteIncomingFiles.fromJson(json['peerFiles']),
      );
    }
    return null;
  }

  static ManagementRoomTarget _target(Map<Object?, Object?> json) => (
    bot: json['kind'] == 'bot',
    id: json['id'] as String? ?? '',
    name: json['name'] as String? ?? '',
  );

  static ManagementRoomDelivery? _delivery(Object? name) => name == null
      ? null
      : ManagementRoomDelivery.values.firstWhere(
          (state) => state.name == name,
          orElse: () => ManagementRoomDelivery.unknown,
        );

  static ManagementRoomTakeBack? _takenBack(Object? name) => name == null
      ? null
      : ManagementRoomTakeBack.values.firstWhere(
          (state) => state.name == name,
          orElse: () => ManagementRoomTakeBack.requested,
        );

  /// What it refers to with links, by message. Empty for an older Host.
  final Map<String, ManagementRoomCitation> citations;

  static Map<String, ManagementRoomCitation> _citations(Object? json) => {
    if (json is List)
      for (final cited in json)
        if (cited case {'messageId': final String id})
          id: (
            state: ManagementRoomCitationState.values
                .where((state) => state.name == cited['state'])
                .firstOrNull,
            author: cited['authorName'] as String? ?? '',
            text: managementWordsOnly(cited['text'] as String? ?? ''),
          ),
  };

  /// Opens in the same way as the Terminal of a worker.
  static ManagementAssignment? _terminal(Object? json) => switch (json) {
    {
      'projectId': final String project,
      'workspaceId': final String workspace,
      'tabId': final String tab,
    } =>
      ManagementAssignment(
        id: '',
        title: json['title'] as String? ?? '',
        state: ManagementAssignmentState.running,
        chatId: '',
        projectId: project,
        workspaceId: workspace,
        workspaceInstanceId: json['workspaceInstanceId'] as String? ?? '',
        workspaceName: json['workspaceName'] as String? ?? '',
        tabId: tab,
      ),
    _ => null,
  };

  final int sequence;
  final String id;

  /// What it is about, or empty when it is no project.
  final String projectId;
  final ManagementRoomAuthor author;
  final String authorName;
  final String text;

  /// The computer that asked this one for the work it is about.
  final String? from;
  final ManagementRemoteIncomingFiles? peerFiles;

  /// When the other computer saw what this message tells.
  final DateTime? remoteAt;

  /// This computer heard of it only later, because it was not connected.
  final bool whileAway;

  /// Unicode scalar ranges matched by fuzzy room search.
  final List<(int, int)> searchMatches;
  final String? workspaceId;
  final String? authorId;
  final String? replyTo;

  /// What happened to a worker. It may be in another state by now.
  final ManagementAssignmentState? event;
  final String? assignmentId;
  final ManagementRoomTarget? target;

  /// Every Bot a message was for, [target] first. Empty when there is only one,
  /// and for an older Host.
  final List<ManagementRoomSent> targets;
  final ManagementRoomDelivery? delivery;
  final String? problem;

  /// Everyone it was for, one or several.
  List<ManagementRoomSent> get sent => targets.isNotEmpty
      ? targets
      : [
          if (target case final target?)
            (
              target: target,
              delivery: delivery,
              problem: problem,
              takenBack: takenBack,
            ),
        ];

  /// Whether that is how far it came at any of them.
  bool isAny(Set<ManagementRoomDelivery> states) =>
      states.contains(delivery) ||
      targets.any((each) => states.contains(each.delivery));

  /// Waits a moment before it leaves, so it can still be undone.
  final bool held;

  /// The automatic turns of its Bot are nearly or all used up for today.
  final ({int used, int limit})? wakes;

  /// An outside Agent wrote these words, so addresses in them stay text.
  final bool externalAgent;

  /// Whether the user asked its reader to ignore it.
  final ManagementRoomTakeBack? takenBack;

  /// Null from an older Host, and for what the Host does not have yet.
  final ManagementRoomOutbound? hostOutbound;

  /// The word of the Host, or else what this app can tell by itself.
  ManagementRoomOutbound get outbound =>
      hostOutbound ?? ManagementRoomOutbound.of(this);
  final DateTime? createdAt;

  /// What its work was called then, when it has another name by now.
  final String? workTitle;

  /// How the message it answers begins, which may not be loaded.
  final ({String author, String text})? quote;

  /// The other messages it answers, when several came in a row.
  final List<({String id, String author, String text})> alsoAnswers;
  final ManagementRoomQuestions? question;
  final List<ManagementAttachment> attachments;

  /// Files the words name and this app may show. The Host has looked for them.
  final List<ManagementAttachment> namedFiles;

  /// Names in the words that lead to a file.
  final List<ManagementFileLink> fileLinks;
  final ManagementRoomChanges? changes;

  /// Everything to show below the words, each file once.
  List<ManagementAttachment> get files => [
    ...attachments,
    for (final file in namedFiles)
      if (!attachments.any(
        (sent) => sent.path != null && sent.path == file.path,
      ))
        file,
  ];

  /// A Terminal the user asked a Bot to open.
  final ManagementAssignment? terminal;

  /// A worktree it offers to look at.
  final ManagementReviewTarget? shows;

  /// The conversation it hands over to the lead.
  final ManagementRoomHandoff? handoff;
}

/// The loaded question card answered by [answerId], if there is one.
ManagementRoomMessage? managementRoomQuestionForCardAnswer(
  Iterable<ManagementRoomMessage> messages,
  String answerId,
) {
  for (final message in messages) {
    if (message.question?.cardAnswerId == answerId) return message;
  }
  return null;
}

/// What the user sent and the Host has not confirmed yet. It is shown at once,
/// and stays with its text when it could not be sent.
class ManagementRoomOutgoing {
  ManagementRoomOutgoing({
    required this.id,
    required this.text,
    required this.projectId,
    this.workspaceId,
    this.target,
    this.alsoTo = const [],
    this.replyTo,
    this.quote,
    this.startIn,
    this.remote,
    this.choice = (model: null, effort: null),
    this.join,
    this.attachments = const [],
    required this.sentAt,
  });

  /// Kept when it is sent again, so the Host cannot store it twice.
  final String id;
  final String text;
  final String projectId;
  final String? workspaceId;
  ManagementRoomTarget? target;

  /// More Bots that get it, beside [target].
  final List<ManagementRoomTarget> alsoTo;
  final String? replyTo;
  final ({String author, String text})? quote;

  /// The Agent that is added to the chat first. It is the [target] then.
  ManagementRoomAgent? join;

  /// Where a new Agent of the profile [target] starts with this message.
  final String? startIn;

  /// Set when the new Agent starts on another computer.
  final ManagementRemoteStart? remote;
  final ManagementWorkerChoice choice;
  final DateTime sentAt;

  /// Those already uploaded are ready, so sending again does not repeat them.
  List<ManagementAttachment> attachments;

  /// The IDs of the waiting messages that were joined into this one.
  List<String> joined = const [];

  /// Why it could not be sent, or null while it is on its way.
  String? problem;

  /// Written while the Host was unreachable and never handed to it.
  bool waiting = false;

  /// Handed to the Host, which did not answer. Sent again with the same ID,
  /// which the Host stores only once, and never joined with another.
  bool unconfirmed = false;

  /// The user may no longer write there, so it does not leave.
  bool forbidden = false;

  /// The same message with other words, for one that never left the device.
  ManagementRoomOutgoing withText(String text) =>
      ManagementRoomOutgoing(
          id: id,
          text: text,
          projectId: projectId,
          workspaceId: workspaceId,
          target: target,
          alsoTo: alsoTo,
          replyTo: replyTo,
          quote: quote,
          startIn: startIn,
          remote: remote,
          choice: choice,
          join: join,
          attachments: attachments,
          sentAt: sentAt,
        )
        ..joined = joined
        ..problem = problem
        ..waiting = waiting
        ..unconfirmed = unconfirmed
        ..forbidden = forbidden
        ..offline = offline;

  /// Whether it is only words and files for someone who is there.
  bool get isPlain => startIn == null && remote == null && join == null;

  /// How it is shown while it is held back, or null.
  String? get _held => forbidden && (waiting || unconfirmed)
      ? 'notAllowed'
      : waiting
      ? 'waiting'
      : unconfirmed && problem == null && offline
      ? 'unconfirmed'
      : null;

  /// Whether the Host cannot be asked at the moment.
  bool offline = false;

  /// Above every number the Host gives.
  static const sequence = 1 << 52;

  ManagementRoomDelivery get _delivery => problem == null
      ? ManagementRoomDelivery.sending
      : ManagementRoomDelivery.failed;

  ManagementRoomMessage get message => ManagementRoomMessage(
    sequence: sequence,
    id: id,
    projectId: projectId,
    workspaceId: workspaceId,
    author: ManagementRoomAuthor.user,
    authorName: 'You',
    text: managementSplitEditorContext(text).words,
    editorContext: managementSplitEditorContext(text).context,
    target: target,
    targets: [
      if (alsoTo.isNotEmpty)
        for (final each in [?target, ...alsoTo])
          (target: each, delivery: _delivery, problem: null, takenBack: null),
    ],
    replyTo: replyTo,
    quote: quote,
    delivery: _delivery,
    problem: problem,
    createdAt: sentAt,
    attachments: attachments,
    hostOutbound: switch (_held) {
      final state? => ManagementRoomOutbound(
        state: state,
        canTakeBack: false,
        canRetry: false,
      ),
      null => null,
    },
  );
}

/// What the group chat holds about one project.
class ManagementRoom {
  const ManagementRoom({
    required this.projectId,
    required this.name,
    this.leadBotId,
    this.unread = 0,
    this.readSequence = 0,
    this.lastMessage,
  });

  factory ManagementRoom.fromJson(ManagementJson json) => ManagementRoom(
    projectId: json['projectId'] as String,
    name: json['name'] as String? ?? '',
    leadBotId: json['leadBotId'] as String?,
    unread: json['unread'] as int? ?? 0,
    readSequence: json['readSequence'] as int? ?? 0,
    lastMessage: json['lastMessage'] == null
        ? null
        : ManagementRoomMessage.fromJson(managementJson(json['lastMessage'])),
  );

  final String projectId;
  final String name;

  /// Gets the messages that name nobody.
  final String? leadBotId;
  final int unread;
  final int readSequence;
  final ManagementRoomMessage? lastMessage;
}

class ManagementRoomPage {
  const ManagementRoomPage({
    this.messages = const [],
    this.hasMore = false,
    this.searchSnapshot,
    this.nextSearchOffset,
    this.searchLimited = false,
    this.workers = const [],
    this.reachable = const {},
    this.chats = const {},
    this.agents = const [],
    this.worktrees = const [],
    this.source = const {},
  });

  factory ManagementRoomPage.fromJson(ManagementJson json) {
    final work = managementItems(json['assignments']);
    final start = json['start'];
    return ManagementRoomPage(
      source: json,
      messages: [
        for (final item in managementItems(json['messages']))
          ?ManagementRoomMessage.fromJson(item),
      ],
      hasMore: json['hasMore'] == true,
      searchSnapshot: json['searchSnapshot'] as int?,
      nextSearchOffset: json['nextSearchOffset'] as int?,
      searchLimited: json['searchLimited'] == true,
      workers: [for (final item in work) ?ManagementAssignment.fromJson(item)],
      reachable: {
        for (final item in work)
          if (item['canBeTold'] == true) item['id'] as String,
      },
      chats: {
        for (final item in managementItems(json['chats']))
          (item['projectId'] as String, item['botId'] as String):
              item['chatId'] as String,
      },
      agents: [
        if (start is Map)
          for (final item in managementItems(start['agents']))
            (
              id: item['id'] as String,
              name: item['name'] as String? ?? '',
              agentType: item['agentType'] as String? ?? '',
              saved: item['saved'] == true,
              choosesModel: item['choosesModel'] == true,
              efforts: _texts(item['efforts']),
            ),
      ],
      worktrees: [
        if (start is Map)
          for (final item in managementItems(start['workspaces']))
            (
              id: item['id'] as String,
              name: item['name'] as String? ?? '',
              projectId: item['projectId'] as String? ?? '',
              busy: item['busy'] == true,
            ),
      ],
    );
  }

  /// As the Host sent it, to see whether anything changed.
  final ManagementJson source;

  /// Oldest first.
  final List<ManagementRoomMessage> messages;
  final bool hasMore;
  final int? searchSnapshot;
  final int? nextSearchOffset;

  /// Not every message was compared. With [hasMore] the next page goes on with
  /// the older ones.
  final bool searchLimited;

  /// The work these messages speak of and the workers that can be written to,
  /// as they are now.
  final List<ManagementAssignment> workers;

  /// Workers that take another instruction.
  final Set<String> reachable;

  /// The chat in which a Bot answers, by project and Bot. Only an older Host
  /// has more than one of a Bot.
  final Map<(String, String), String> chats;

  /// Agents that can start, and where. An older Host may not say.
  final List<ManagementRoomStartAgent> agents;
  final List<ManagementRoomStartWorktree> worktrees;
}

/// Who gets the messages that name nobody. The lead stays the same Bot while
/// the Agent behind it changes.
class ManagementRoomLead {
  const ManagementRoomLead({
    required this.id,
    required this.name,
    this.instructions = '',
    this.provider,
    this.asksFirst = false,
    this.archived = false,
    this.chatId,
    this.models = const {},
    this.choosesModel = false,
    this.modelName,
    this.effortName,
    this.signedOut = false,
    this.phase,
    this.suggestion,
    this.usage,
    this.approval,
    this.cache,
    this.freshChat,
    this.agentRenewal,
  });

  factory ManagementRoomLead.fromJson(ManagementJson json) {
    final models = json['models'];
    return ManagementRoomLead(
      id: json['id'] as String,
      name: json['name'] as String? ?? '',
      instructions: json['instructions'] as String? ?? '',
      provider: json['provider'] as String?,
      asksFirst: json['asksFirst'] == true,
      archived: json['archived'] == true,
      chatId: json['chatId'] as String?,
      models: {
        if (models is Map)
          for (final MapEntry(:key, :value) in models.entries)
            if (key is String && value is String) key: value,
      },
      choosesModel: json['choosesModel'] == true,
      modelName: json['modelName'] as String?,
      effortName: json['effortName'] as String?,
      signedOut: json['signedOut'] == true,
      phase: json['phase'] as String?,
      suggestion: json['suggestion'] as String?,
      usage: json['usage'] is Map ? managementJson(json['usage']) : null,
      approval: ManagementLeadApproval.fromJson(json['approval']),
      cache: ManagementCache.fromJson(json['cache']),
      freshChat: ManagementFreshChat.fromJson(json['freshChat']),
      agentRenewal: ManagementAgentRenewalSettings.fromJson(
        json['agentRenewal'],
      ),
    );
  }

  /// Null for an older Host.
  final ManagementFreshChat? freshChat;

  /// Null for an older Host.
  final ManagementAgentRenewalSettings? agentRenewal;

  final String id;
  final String name;
  final String instructions;
  final String? provider;

  /// Its Agent runs without an account, so its models are not known.
  final bool signedOut;

  /// Whether it is told to ask before it starts a worker.
  final bool asksFirst;
  final bool archived;

  /// The chat in which it answers.
  final String? chatId;

  /// The model last used with each provider.
  final Map<String, String> models;

  /// False for an older Host, where only the chat of the lead can do it.
  final bool choosesModel;

  /// What it uses now, or with its next answer.
  final String? modelName;
  final String? effortName;

  /// What its Agent expects the user to write next. Few Agents offer it.
  final String? suggestion;

  /// What it asks to be allowed. Only a computer gets it.
  final ManagementLeadApproval? approval;
  final ManagementCache? cache;

  /// The tokens `used` of the `size` of its context, once its Agent said so.
  final ManagementJson? usage;

  /// Of its conversation, such as `running` while it answers.
  final String? phase;
  bool get works => phase == 'running' || phase == 'queued';
}

/// What can be chosen for an Agent of the lead.
class ManagementRoomLeadOptions {
  const ManagementRoomLeadOptions({
    this.current = false,
    this.phase,
    this.loading = false,
    this.changePending = false,
    this.signedOut = false,
    this.configOptions = const [],
  });

  factory ManagementRoomLeadOptions.fromJson(ManagementJson json) =>
      ManagementRoomLeadOptions(
        current: json['current'] == true,
        phase: json['phase'] as String?,
        loading: json['loading'] == true,
        changePending: json['changePending'] == true,
        signedOut: json['signedOut'] == true,
        configOptions: managementItems(json['configOptions']),
      );

  /// Whether this is the Agent the lead has now.
  final bool current;
  final String? phase;
  final bool loading;
  final bool changePending;

  /// Its Agent runs without an account. The Host looks again by itself.
  final bool signedOut;

  /// As the Agent last reported them, or empty when it never did.
  final List<ManagementJson> configOptions;
}

/// One ordered fallback entry used when proposing a worker without profileId.
class ManagementDispatchOrderPreview {
  const ManagementDispatchOrderPreview({
    required this.agent,
    this.model,
    this.effort,
    required this.rank,
    required this.listIndex,
    required this.reasonKind,
    this.percent,
    this.resetsInHours,
  });

  factory ManagementDispatchOrderPreview.fromJson(ManagementJson json) =>
      ManagementDispatchOrderPreview(
        agent: json['agent'] as String? ?? '',
        model: json['model'] as String?,
        effort: json['effort'] as String?,
        rank: json['rank'] as int? ?? 1,
        listIndex: json['listIndex'] as int? ?? 1,
        reasonKind: json['reasonKind'] as String? ?? 'unknown',
        percent: json['percent'] as int?,
        resetsInHours: json['resetsInHours'] as int?,
      );

  final String agent;
  final String? model;
  final String? effort;
  final int rank;
  final int listIndex;
  final String reasonKind;
  final int? percent;
  final int? resetsInHours;
}

class ManagementDispatchOrderEntry {
  const ManagementDispatchOrderEntry({
    required this.agent,
    this.model,
    this.effort,
    this.excludedWorkTypes = const [],
  });

  static ManagementDispatchOrderEntry? fromJson(ManagementJson json) {
    final agent = json['agent'];
    if (agent is! String || agent.isEmpty) return null;
    final model = json['model'];
    final effort = json['effort'];
    return ManagementDispatchOrderEntry(
      agent: agent,
      model: model is String && model.isNotEmpty ? model : null,
      effort: effort is String && effort.isNotEmpty ? effort : null,
      excludedWorkTypes:
          (json['excludedWorkTypes'] as List?)?.whereType<String>().toList() ??
          const [],
    );
  }

  final String agent;
  final String? model;
  final String? effort;

  final List<String> excludedWorkTypes;

  ManagementJson toJson() => {
    'agent': agent,
    if (excludedWorkTypes.isNotEmpty) 'excludedWorkTypes': excludedWorkTypes,
    if (model case final value? when value.isNotEmpty) 'model': value,
    if (effort case final value? when value.isNotEmpty) 'effort': value,
  };

  @override
  bool operator ==(Object other) =>
      other is ManagementDispatchOrderEntry &&
      other.agent == agent &&
      other.model == model &&
      other.effort == effort &&
      other.excludedWorkTypes.join(",") == excludedWorkTypes.join(",");

  @override
  int get hashCode =>
      Object.hash(agent, model, effort, Object.hashAll(excludedWorkTypes));
}

/// The words of a Bot since its last tool, or the tool it uses.
typedef ManagementRoomLiveReply = ({
  String botId,
  String name,
  String text,
  String? tool,
});

/// The group chat as a whole, with everyone who can be written to in it.
class ManagementRoomState {
  const ManagementRoomState({
    this.leadBotId,
    this.lead,
    this.canSaveLead = false,
    this.unread = 0,
    this.readSequence = 0,
    this.people = const ManagementRoomPage(),
    this.showsRelations = false,
    this.showsLive,
    this.undoSeconds = 0,
    this.wakesADay,
    this.remindMinutes,
    this.reportDelay,
    this.wakesToday,
    this.workerLimit,
    this.reportFormat,
    this.quotaAutoResume,
    this.quotaHandover,
    this.quotaHandoverAfterMinutes,
    this.dispatchOrderMode,
    this.dispatchOrderPreview = const [],
    this.diskSpaceThresholds,
    this.leadOrder,
    this.dispatchOrder,
    this.restrictDispatch,
    this.keepWarm,
    this.live = const [],
    this.features = const {},
    this.fuzzySearch = false,
    this.pins = const [],
    this.questions = const [],
    this.waiting = const [],
    this.todos = const [],
    this.settingsNews,
    this.leadMissing,
    this.peers = const [],
    this.remoteRooms = const [],
    this.changesAnnounced = false,
    this.source = const {},
  });

  /// [source] is the whole answer, which also names the projects.
  factory ManagementRoomState.fromJson(
    ManagementJson json, {
    ManagementJson? source,
  }) => ManagementRoomState(
    source: source ?? json,
    leadBotId: json['leadBotId'] as String?,
    lead: json['lead'] is Map
        ? ManagementRoomLead.fromJson(managementJson(json['lead']))
        : null,
    canSaveLead: json.containsKey('lead'),
    unread: json['unread'] as int? ?? 0,
    readSequence: json['readSequence'] as int? ?? 0,
    showsRelations: json['showsRelations'] == true,
    changesAnnounced: json['changesAnnounced'] == true,
    showsLive: json['liveReplies'] as bool?,
    undoSeconds: json['undoSeconds'] as int? ?? 0,
    wakesADay: json['wakesADay'] as int?,
    remindMinutes: json['remindMinutes'] as int?,
    reportDelay: ManagementReportDelay.fromJson(json['reportDelay']),
    wakesToday: ManagementWakeDay.today(json['wakeLog']),
    workerLimit: json['workerLimit'] as int?,
    reportFormat: switch (json['reportFormat']) {
      'outline' || 'full' => json['reportFormat'] as String,
      _ => null,
    },
    quotaAutoResume: json['quotaAutoResume'] as bool?,
    quotaHandover: switch (json['quotaHandover']) {
      'off' || 'askLead' || 'auto' => json['quotaHandover'] as String,
      _ => null,
    },
    quotaHandoverAfterMinutes: json['quotaHandoverAfterMinutes'] as int?,
    dispatchOrderMode: switch (json['dispatchOrderMode']) {
      'auto' || 'manual' => json['dispatchOrderMode'] as String,
      _ => null,
    },
    dispatchOrderPreview: [
      for (final item in managementList(json['dispatchOrderPreview']))
        if (item is Map)
          ManagementDispatchOrderPreview.fromJson(managementJson(item)),
    ],
    diskSpaceThresholds: switch (json['diskSpaceThresholds']) {
      final Map<Object?, Object?> items => {
        for (final MapEntry(:key, :value) in items.entries)
          if (key is String && value is int && value > 0) key: value,
      },
      _ => null,
    },
    leadOrder: switch (json['leadOrder']) {
      final List<Object?> items => [
        for (final item in managementItems(items))
          ?ManagementDispatchOrderEntry.fromJson(item),
      ],
      _ => null,
    },
    restrictDispatch: json['restrictDispatch'] is bool
        ? json['restrictDispatch'] as bool
        : null,
    dispatchOrder: switch (json['dispatchOrder']) {
      final List<Object?> items => [
        for (final item in managementItems(items))
          ?ManagementDispatchOrderEntry.fromJson(item),
      ],
      _ => null,
    },
    settingsNews: switch (json['settingsNews']) {
      {'revision': final int _, 'deviceName': final String device} => device,
      _ => null,
    },
    leadMissing: switch (json['leadMissing']) {
      {'looking': final bool looking, 'problems': final List<Object?> found} =>
        (looking: looking, problems: managementItems(found)),
      _ => null,
    },
    keepWarm: ManagementKeepWarm.fromJson(json['keepWarm']),
    peers: [
      for (final item in managementItems(json['peers'] ?? const []))
        if (item['runtimeId'] case final String id)
          (runtimeId: id, name: item['name'] as String? ?? ''),
    ],
    remoteRooms: [
      for (final item in managementItems(json['remoteProjects'] ?? const []))
        if (item case {
          'projectId': final String project,
          'runtimeId': final String runtime,
        })
          (
            projectId: project,
            runtimeId: runtime,
            hostName: item['hostName'] as String? ?? '',
            name: item['name'] as String? ?? '',
          ),
    ],
    features: {
      if (json['features'] case final List<Object?> features)
        ...features.whereType<String>(),
    },
    fuzzySearch: json['fuzzySearch'] == true,
    pins: [
      for (final item in managementItems(json['pins'] ?? const []))
        ?ManagementRoomMessage.fromJson(item),
    ],
    questions: [
      for (final item in managementItems(json['questions'] ?? const []))
        if (ManagementRoomMessage.fromJson(item) case final asked?
            when asked.question != null)
          asked,
    ],
    waiting: [
      for (final item in managementItems(json['waiting'] ?? const []))
        if (item case {
          'id': final String id,
          'botId': final String bot,
          'chatId': final String chat,
        })
          (
            id: id,
            proposal: item['kind'] == 'proposal',
            botId: bot,
            name: item['botName'] as String? ?? '',
            chatId: chat,
            title: item['title'] as String? ?? '',
          ),
    ],
    todos: [
      for (final item in managementItems(json['todos'] ?? const []))
        ?ManagementLeadTodo.fromJson(item),
    ],
    live: [
      for (final item in managementItems(json['live'] ?? const []))
        if (item['botId'] case final String id)
          (
            botId: id,
            name: item['name'] as String? ?? '',
            text: item['text'] as String? ?? '',
            tool: item['tool'] as String?,
          ),
    ],
    people: ManagementRoomPage.fromJson({
      'assignments': json['workers'],
      'start': json['start'],
    }),
  );

  /// As the Host sent it, to see whether anything changed.
  final ManagementJson source;

  /// Whether the Host tells of every change of what this holds.
  final bool changesAnnounced;

  /// Gets the messages that name nobody.
  final String? leadBotId;
  final ManagementRoomLead? lead;

  /// False for an older Host, which says nothing about [lead].
  final bool canSaveLead;
  final int unread;
  final int readSequence;

  /// Whether it can tell which messages belong together.
  final bool showsRelations;

  /// Whether everything an Agent says shows while it works, or only its
  /// answers. Null for an older Host, which knows only the latter.
  final bool? showsLive;

  /// How long a message waits before it leaves. 0 when it does not.
  final int undoSeconds;

  /// How often a Bot may be told about its Agents in one day. Null for an
  /// older Host.
  final int? wakesADay;

  /// When the lead is reminded of a report it has not checked.
  final int? remindMinutes;

  /// Whether finished reports wait for each other. Null for an older Host.
  final ManagementReportDelay? reportDelay;

  /// How often the lead was woken today. Null when it was not.
  final ManagementWakeDay? wakesToday;

  /// How many Agents a Bot may have at work at once. Null is no limit, and
  /// also what an older Host says, which lacks the feature of this name.
  final int? workerLimit;

  /// Whether dispatched Agents reply with `'outline'` or `'full'`. Null for
  /// an older Host.
  final String? reportFormat;

  /// Whether quota-paused Agents resume automatically after quota recovery or
  /// reset time. Null for an older Host.
  final bool? quotaAutoResume;

  /// `'off'`, `'askLead'`, or `'auto'`. Null for an older Host.
  final String? quotaHandover;

  /// Wait threshold in minutes before handing over. Null for an older Host.
  final int? quotaHandoverAfterMinutes;

  /// `'auto'` (quota-paced, default) or `'manual'` (strict list order). Null
  /// for an older Host.
  final String? dispatchOrderMode;

  /// Effective dispatch ranking with structured reason codes from the Host.
  final List<ManagementDispatchOrderPreview> dispatchOrderPreview;

  /// Per-drive disk space reminder thresholds in GB. Null for an older Host.
  final Map<String, int>? diskSpaceThresholds;

  /// Independent of worker dispatch. Empty disables automatic switching.
  final List<ManagementDispatchOrderEntry>? leadOrder;

  /// Ordered fallback list used when a worker is proposed without profileId.
  /// Null for an older Host.
  final List<ManagementDispatchOrderEntry>? dispatchOrder;
  final bool? restrictDispatch;
  final ManagementKeepWarm? keepWarm;

  /// The computer that uploaded lead settings which were not reviewed here.
  /// Null without any, for a phone and for an older Host.
  final String? settingsNews;

  /// Why the Host could not set up a lead: each of `problems` is like the
  /// `nativeProblem` of its `provider`. `looking` while one may still be
  /// found. Null with a lead and for an older Host.
  final ({bool looking, List<ManagementJson> problems})? leadMissing;

  /// The other computers this one may send work to. Empty with one computer
  /// only, for a phone and for an older Host.
  final List<ManagementRoomPeer> peers;

  /// The projects of other computers that this chat has work of.
  final List<ManagementRemoteRoom> remoteRooms;

  /// What the Bots are saying right now.
  final List<ManagementRoomLiveReply> live;

  /// What this Host can do, such as `attachments`. Everything else is hidden.
  final Set<String> features;
  final bool fuzzySearch;

  /// The newest pin first. Long ones are cut.
  final List<ManagementRoomMessage> pins;

  /// What Bots and Agents asked and nobody answered yet, the oldest first.
  /// Empty for an older Host.
  final List<ManagementRoomMessage> questions;
  final List<ManagementRoomWaitingBot> waiting;
  final List<ManagementLeadTodo> todos;

  /// Without messages.
  final ManagementRoomPage people;

  /// Everything that waits for the user. An Agent that shows a question counts
  /// once.
  int get waitsForUser {
    final asked = {for (final one in questions) one.assignmentId};
    return questions.length +
        waiting.length +
        people.workers
            .where(
              (worker) =>
                  worker.remote == null &&
                  worker.state == ManagementAssignmentState.needsInput &&
                  !asked.contains(worker.id),
            )
            .length;
  }
}

/// Whether two answers of the Host say the same.
bool managementSameJson(Object? a, Object? b) => switch ((a, b)) {
  (final Map<Object?, Object?> a, final Map<Object?, Object?> b) =>
    identical(a, b) ||
        a.length == b.length &&
            a.entries.every(
              (entry) =>
                  b.containsKey(entry.key) &&
                  managementSameJson(entry.value, b[entry.key]),
            ),
  (final List<Object?> a, final List<Object?> b) =>
    identical(a, b) ||
        a.length == b.length &&
            a.indexed.every((item) => managementSameJson(item.$2, b[item.$1])),
  _ => a == b,
};

/// Messages a remote app reads at once. A message can have 16 KiB, and the relay
/// closes the connection of an app that falls 16 frames of 48 KiB behind, so the
/// 60 the Host sends otherwise can be too many on a slow line.
const managementRemoteRoomPage = 30;

extension ManagementRoomRequests on ManagementAgentClient {
  /// The projects to filter by, and the chat itself. An older Host, which has
  /// a group for each project instead, does not send the latter. With [copies]
  /// only what changed is sent.
  Future<(List<ManagementRoom>, ManagementRoomState?)> rooms([
    ManagementRoomCopies? copies,
  ]) async {
    final json = await (copies?.read(this, 'rooms') ?? request('rooms'));
    return (
      [
        for (final room in managementItems(json['rooms']))
          ManagementRoom.fromJson(room),
      ],
      json['room'] is Map
          ? ManagementRoomState.fromJson(
              managementJson(json['room']),
              source: json,
            )
          : null,
    );
  }

  /// Without [projectId], the messages of all projects.
  Future<ManagementRoomPage> roomMessages({
    String? projectId,
    String? workspaceId,
    int? before,
    ManagementRoomCopies? copies,
  }) async {
    final payload = {
      'projectId': ?projectId,
      'workspaceId': ?workspaceId,
      'beforeSequence': ?before,
      if (isRemote) 'limit': managementRemoteRoomPage,
    };
    return ManagementRoomPage.fromJson(
      await (copies?.read(this, 'roomMessages', payload) ??
          request('roomMessages', payload)),
    );
  }

  /// What led to a message and what came of it, oldest first.
  Future<ManagementRoomPage> roomRelations(String id) async =>
      ManagementRoomPage.fromJson(
        await request('roomRelations', {'messageId': id}),
      );

  /// The same [id] is stored once, so a failed request can be repeated.
  static ManagementRoomMessage? _stored(ManagementJson answer) =>
      answer['message'] is Map
      ? ManagementRoomMessage.fromJson(managementJson(answer['message']))
      : null;

  static ManagementJson _files(List<ManagementAttachment> files) => {
    if (files.isNotEmpty)
      'attachments': [for (final file in files) file.toRequest()],
  };

  /// The message as it was stored, or null when the Host does not say.
  Future<ManagementRoomMessage?> postRoomMessage({
    required String id,
    required String projectId,
    required String text,
    String? workspaceId,
    String? replyTo,
    ManagementRoomTarget? target,
    List<ManagementRoomTarget> alsoTo = const [],
    List<ManagementAttachment> attachments = const [],
    bool undo = false,
    // Only after the Host refused with `taken_over` and the user agreed. An
    // older Host refuses the field.
    bool confirmed = false,
  }) async => _stored(
    await request('postRoomMessage', {
      'messageId': id,
      'projectId': projectId,
      'text': text,
      'workspaceId': ?workspaceId,
      'replyTo': ?replyTo,
      if (target != null)
        'target': {'kind': target.bot ? 'bot' : 'assignment', 'id': target.id},
      if (alsoTo.isNotEmpty) 'alsoTo': [for (final bot in alsoTo) bot.id],
      if (undo) 'undo': true,
      if (confirmed) 'confirmed': true,
      ..._files(attachments),
    }),
  );

  /// Starts an Agent with [text] as its task. The same [id] starts it once.
  Future<ManagementRoomMessage?> startRoomWorker({
    required String id,
    required String projectId,
    required String workspaceId,
    required String profileId,
    required String text,
    ManagementWorkerChoice choice = (model: null, effort: null),
    List<ManagementAttachment> attachments = const [],
  }) async => _stored(
    await request('startRoomWorker', {
      'messageId': id,
      'projectId': projectId,
      'workspaceId': workspaceId,
      'profileId': profileId,
      'text': text,
      'model': ?choice.model,
      'effort': ?choice.effort,
      ..._files(attachments),
    }, const Duration(seconds: 60)),
  );

  /// Asks the program of an Agent the first time, which can take seconds.
  Future<ManagementAgentModels> roomAgentModels(String profileId) async {
    final answer = await request('roomAgentModels', {
      'profileId': profileId,
    }, const Duration(seconds: 60));
    return managementAgentModels(answer);
  }

  /// Interrupts the worker that a queued message waits for.
  Future<void> sendRoomMessageNow(String id) =>
      request('sendRoomMessageNow', {'messageId': id});
  Future<void> cancelRoomMessage(String id) =>
      request('cancelRoomMessage', {'messageId': id});

  /// [choices] holds the chosen positions of each question, and [own] what the
  /// user wrote for it. An older Host does not know [own]. The answer is a
  /// message with this [id].
  Future<void> answerRoomQuestion({
    required String id,
    required String questionId,
    required List<List<int>> choices,
    List<String?> own = const [],
  }) => request('answerRoomQuestion', {
    'messageId': id,
    'questionId': questionId,
    'choices': choices,
    if (own.any((text) => text != null)) 'own': own,
  });

  /// Closes a question without an answer. A Bot that stopped its work for it
  /// gets [text] as a message with this [id].
  Future<void> dismissRoomQuestion({
    required String id,
    required String questionId,
    required String text,
  }) => request('dismissRoomQuestion', {
    'messageId': id,
    'questionId': questionId,
    'text': text,
  });

  /// Accepts or cancels a frozen Bot preview through an explicit app action.
  Future<void> resolveBotCreationQuestion({
    required String id,
    required String questionId,
    required bool approved,
  }) => request('resolveBotCreationQuestion', {
    'messageId': id,
    'questionId': questionId,
    'approved': approved,
  });

  /// Types [text] into the Terminal of the Agent the card names. Only a press
  /// of the user may call it. The Host refuses other words or another Terminal.
  Future<void> sendQuestionToAgent({
    required String id,
    required String questionId,
    required String tabId,
    required String text,
  }) => request('sendQuestionToAgent', {
    'messageId': id,
    'questionId': questionId,
    'tabId': tabId,
    'text': text,
  });

  /// [confirmed] goes out only after the Host refused without it.
  Future<void> retryRoomMessage(String id, {bool confirmed = false}) => request(
    'retryRoomMessage',
    {'messageId': id, if (confirmed) 'confirmed': true},
  );
  Future<void> setRoomUndo({required bool enabled}) =>
      request('setRoomUndo', {'enabled': enabled});

  /// Asks whoever got the message to ignore it.
  Future<void> recallRoomMessage(String id) =>
      request('recallRoomMessage', {'messageId': id});

  Future<void> setRoomLiveReplies({required bool live}) =>
      request('setRoomLiveReplies', {'live': live});
  Future<void> markRoomRead(String projectId, int sequence) =>
      request('markRoomRead', {'projectId': projectId, 'sequence': sequence});

  /// Creates the lead or changes it. The Host refuses while the lead answers,
  /// and another Agent takes a while to take over.
  Future<void> saveRoomLead({
    required String name,
    required String instructions,
    required String provider,
    required bool asksFirst,
    String? model,
  }) => request('saveRoomLead', {
    'name': name,
    'instructions': instructions,
    'provider': provider,
    'asksFirst': asksFirst,
    'model': ?model,
  }, const Duration(seconds: 60));

  /// Makes a lead when there is none, with Claude Code if it is there. Null
  /// while no Agent can be used. [recheck] asks the programs again instead of
  /// repeating what they said a moment ago. Only for a Host with `recheckLead`.
  Future<ManagementRoomLead?> ensureRoomLead({
    required String name,
    required String instructions,
    bool recheck = false,
  }) async {
    final answer = await request('ensureRoomLead', {
      'name': name,
      'instructions': instructions,
      if (recheck) 'recheck': true,
    }, const Duration(seconds: 60));
    final lead = answer['lead'];
    return lead is Map
        ? ManagementRoomLead.fromJson(managementJson(lead))
        : null;
  }

  /// Without [provider], for the Agent of the lead. [load] starts that Agent
  /// without a message, so it reports what can be chosen.
  Future<ManagementRoomLeadOptions> roomLeadOptions({
    String? provider,
    bool load = false,
  }) async => ManagementRoomLeadOptions.fromJson(
    await request('roomLeadOptions', {
      'provider': ?provider,
      if (load) 'load': true,
    }, const Duration(seconds: 60)),
  );

  /// The Host refuses while the lead answers.
  Future<ManagementRoomLeadOptions> setRoomLeadOption(
    String configId,
    String value,
  ) async => ManagementRoomLeadOptions.fromJson(
    await request('setRoomLeadOption', {
      'configId': configId,
      'value': value,
    }, const Duration(seconds: 60)),
  );
}

/// How finished reports of Agents wait before the lead is woken.
class ManagementReportDelay {
  const ManagementReportDelay({
    required this.combineReports,
    required this.mergeMinutes,
    required this.reportCount,
    required this.todoNow,
  });

  static ManagementReportDelay? fromJson(Object? json) => switch (json) {
    {
      'combineReports': final bool combineReports,
      'mergeMinutes': final int mergeMinutes,
      'reportCount': final int reportCount,
      'todoNow': final bool todoNow,
    } =>
      ManagementReportDelay(
        combineReports: combineReports,
        mergeMinutes: mergeMinutes,
        reportCount: reportCount,
        todoNow: todoNow,
      ),
    _ => null,
  };

  final bool combineReports;
  final int mergeMinutes;
  final int reportCount;
  final bool todoNow;
}

/// The wakes of the lead on one day, by reason.
class ManagementWakeDay {
  const ManagementWakeDay({required this.count, required this.reasons});

  static ManagementWakeDay? today(Object? days) {
    if (days case [{'count': final int count, 'reasons': final Map reasons}]) {
      return ManagementWakeDay(
        count: count,
        reasons: {
          for (final MapEntry(:key, :value) in reasons.entries)
            if (key is String && value is int) key: value,
        },
      );
    }
    return null;
  }

  final int count;
  final Map<String, int> reasons;
}
