import 'management_room.dart';

/// Where a question stands. The Host says it with a code.
enum ManagementRoomQuestionState {
  waiting,
  answered,
  withdrawn,
  notNeeded,
  replaced,

  /// The user did in the Terminal what it waited for.
  terminal,

  /// No longer asked, and nothing tells why.
  closed;

  /// How an older Host is read.
  static ManagementRoomQuestionState of(ManagementRoomQuestions asked) {
    if (asked.open) return waiting;
    if (asked.answers != null || asked.answeredBy != null) return answered;
    return switch (asked.ended?.how) {
      ManagementRoomQuestionEnd.withdrawn => withdrawn,
      ManagementRoomQuestionEnd.notNeeded => notNeeded,
      ManagementRoomQuestionEnd.replaced => replaced,
      ManagementRoomQuestionEnd.terminal => terminal,
      null => closed,
    };
  }
}
