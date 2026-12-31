import 'package:alera_management/alera_management.dart';
import 'package:uuid/uuid.dart';

import 'management_room_act.dart';

/// What the user says to a question that waits for them.
class ManagementRoomAnswers {
  ManagementRoomAnswers({required this.client, required this.act});

  final ManagementAgentClient Function() client;
  final ManagementRoomAct act;

  Future<bool> answer(
    ManagementRoomMessage message,
    List<List<int>> choices, [
    List<String?> own = const [],
  ]) => act(
    () => client().answerRoomQuestion(
      id: const Uuid().v4(),
      questionId: message.id,
      choices: choices,
      own: own,
    ),
    'The answer could not be sent. The question may be closed.',
    reasons: true,
  );

  Future<bool> dismiss(ManagementRoomMessage message, String text) => act(
    () => client().dismissRoomQuestion(
      id: const Uuid().v4(),
      questionId: message.id,
      text: text,
    ),
    'The question could not be closed. It may be closed already.',
    reasons: true,
  );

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
