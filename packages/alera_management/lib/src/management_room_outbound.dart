import 'management_room.dart';

/// How far a message came and what can still be done with it. The Host says it
/// with codes. [ManagementRoomOutbound.of] is how an older Host is read, and
/// what this app knows of a message the Host does not have yet.
class const ManagementRoomOutbound({
  /// `held`, `arrivalUnknown`, `askingPeer`, or how far it was delivered.
  required final String? state,

  /// Its reader has it and nobody asked yet to ignore it.
  required final bool canTakeBack,

  /// Whether it can be sent again, as far as the message tells. The Agent it is
  /// for also has to be there.
  required final bool canRetry,
}) {
  static ManagementRoomOutbound? fromJson(Object? json) => switch (json) {
    {'canTakeBack': final bool takeBack, 'canRetry': final bool retry} =>
      ManagementRoomOutbound(
        state: json['state'] as String?,
        canTakeBack: takeBack,
        canRetry: retry,
      ),
    _ => null,
  };

  factory ManagementRoomOutbound.of(ManagementRoomMessage message) {
    final target = message.target;
    final delivery = message.delivery;
    final remote = message.projectId.startsWith('peer:');
    final further =
        remote && target != null && !target.bot && target.id != message.id;
    return ManagementRoomOutbound(
      state: message.held
          ? 'held'
          : remote && delivery == ManagementRoomDelivery.uncertain
          ? (further ? 'arrivalUnknown' : 'askingPeer')
          : delivery?.name,
      canTakeBack:
          message.author == ManagementRoomAuthor.user &&
          !remote &&
          message.takenBack == null &&
          message.sent.every((each) => each.takenBack == null) &&
          message.isAny(const {
            ManagementRoomDelivery.answering,
            ManagementRoomDelivery.delivered,
            ManagementRoomDelivery.answered,
            ManagementRoomDelivery.interrupted,
            ManagementRoomDelivery.uncertain,
          }),
      canRetry:
          (message.isAny(const {ManagementRoomDelivery.failed}) ||
              further &&
                  message.isAny(const {ManagementRoomDelivery.uncertain})) &&
          (message.from == null || target != null),
    );
  }
}
