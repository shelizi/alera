import 'package:alera_management/alera_management.dart';
import 'package:uuid/uuid.dart';

import 'management_close_question.dart';
import 'management_host_reason.dart';
import 'management_room_act.dart';

/// What the user says to a question that waits for them.
class ManagementRoomAnswers {
  ManagementRoomAnswers({
    required this.client,
    required this.act,
    required this.offline,
    required this.forbidden,
    required this.disposed,
    required this.noAnswer,
    required this.looks,
    required this.look,
    required this.keep,
    required this.sendLater,
    required this.lost,
    required this.refresh,
    required this.notify,
  });

  final ManagementAgentClient Function() client;
  final ManagementRoomAct act;
  final bool Function() offline;
  final bool Function() forbidden;
  final bool Function() disposed;

  /// Whether an error leaves open what the Host would say.
  final bool Function(Object error) noAnswer;

  /// Whether the Host can be asked about one question, with [look].
  final bool Function() looks;
  final Future<ManagementRoomMessage?> Function(String id) look;

  /// Writes down again what waits.
  final void Function() keep;
  final void Function() sendLater;

  /// Told when an answer was not sent after all.
  final void Function() lost;
  final void Function() refresh;
  final void Function() notify;

  /// The answers that have not reached the Host, by question.
  Map<String, ManagementWaitingAnswer> waiting = {};

  /// Why an answer that waited was not sent after all.
  String? notice;

  /// Takes back an answer that has not left, so it can be changed.
  void cancel(String question) {
    if (waiting.remove(question) == null) return;
    keep();
    notify();
  }

  /// False while it has not reached the Host. Offline it waits and then leaves
  /// by itself, unless it agrees to an action, which needs the Host now.
  Future<bool> answer(
    ManagementRoomMessage message,
    List<List<int>> choices, [
    List<String?> own = const [],
  ]) async {
    final ManagementWaitingAnswer answer = (
      id: const Uuid().v4(),
      questionId: message.id,
      choices: choices,
      own: own,
    );
    final queues = !managementNeedsHostNow(message.question);
    if (queues && (offline() || forbidden())) {
      if (forbidden()) return false;
      waiting[message.id] = answer;
      keep();
      notify();
      return false;
    }
    var waits = false;
    final sent = await act(
      () async {
        try {
          await _post(answer);
        } catch (error) {
          if (!queues || !noAnswer(error)) rethrow;
          // It may have arrived, which is looked up before it is sent again.
          waits = true;
          waiting[message.id] = answer;
          keep();
          sendLater();
        }
      },
      'The answer could not be sent. The question may be closed.',
      reasons: true,
    );
    return sent && !waits;
  }

  Future<void> _post(ManagementWaitingAnswer answer) =>
      client().answerRoomQuestion(
        id: answer.id,
        questionId: answer.questionId,
        choices: answer.choices,
        own: answer.own,
      );

  /// Sends a waiting answer. Looks first whether the question is still asked:
  /// it may have been answered, withdrawn or replaced meanwhile.
  Future<void> send(ManagementWaitingAnswer answer) async {
    final question = answer.questionId;
    if (disposed() || offline() || forbidden()) return;
    if (waiting[question]?.id != answer.id) return;
    String? why;
    try {
      final asked = looks() ? (await look(question))?.question : null;
      if (looks() && (asked == null || !asked.open)) {
        // It arrived before, and only the reply was lost.
        if (asked?.answeredBy?.id != answer.id) {
          why = switch (asked == null
              ? ManagementRoomQuestionState.closed
              : ManagementRoomQuestionState.of(asked)) {
            ManagementRoomQuestionState.answered =>
              'The question was already answered. Your answer was not sent.',
            ManagementRoomQuestionState.withdrawn =>
              'The question was withdrawn. Your answer was not sent.',
            ManagementRoomQuestionState.terminal => 'This question was handled in the Terminal. Your answer was not sent.',
            ManagementRoomQuestionState.replaced => 'The question was replaced by a new one. Your answer was not sent.',
            _ => 'The question is closed. Your answer was not sent.',
          };
        }
      } else {
        // Taken back while it was looked up.
        if (waiting[question]?.id != answer.id) return;
        await _post(answer);
      }
    } catch (error) {
      // Without a word of the Host it stays and is tried after the next
      // reconnect.
      why = managementHostReason(error);
      if (why == null) return sendLater();
    }
    if (disposed()) return;
    waiting.remove(question);
    if (why != null) {
      notice = why;
      lost();
    }
    keep();
    refresh();
    notify();
  }

  Future<bool> dismiss(ManagementRoomMessage message, String text) => act(
    () => client().dismissRoomQuestion(
      id: const Uuid().v4(),
      questionId: message.id,
      text: text,
    ),
    'The question could not be closed. It may be closed already.',
    reasons: true,
  );

  /// The press of the user that types the words of a card into a Terminal.
  /// It is never stored to leave later.
  Future<bool> sendToAgent(ManagementRoomMessage message) async {
    final agent = message.question?.agent;
    final words = agent?.send;
    if (agent == null || words == null) return false;
    return act(
      () => client().sendQuestionToAgent(
        id: const Uuid().v4(),
        questionId: message.id,
        tabId: agent.tabId,
        text: words,
      ),
      'The words could not be sent. Open the Terminal to look.',
      reasons: true,
    );
  }

  Future<bool> resolveBotCreation(
    ManagementRoomMessage message,
    bool approved,
  ) => act(
    () => client().resolveBotCreationQuestion(
      id: const Uuid().v4(),
      questionId: message.id,
      approved: approved,
    ),
    'The Bot preview could not be resolved. Check the settings and try again.',
    reasons: true,
  );
}
