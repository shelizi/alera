import 'package:alera_management/alera_management.dart';

import 'management_assignment_card.dart';

/// The last report of each worker that reported here. The Host names it, and
/// for an older one the last of these messages is taken.
Map<String, String> managementRoomLastReports(
  List<ManagementRoomMessage> messages,
  ManagementAssignment? Function(String? id) worker,
) => {
  for (final message in messages)
    if (message.assignmentId case final id?
        when message.event == ManagementAssignmentState.reported)
      id: worker(id)?.reportMessageId ?? message.id,
};

/// Where each worker was heard of last, which alone offers what can be done
/// with it now. It depends on what came after, so no Host says it of a message:
/// an app holds everything from some message on, and reads it from that.
Map<String, String> managementRoomNewest(
  List<ManagementRoomMessage> messages,
  ManagementRoomAccepted accepted,
) => {
  for (final message in messages)
    if (message.assignmentId case final id?) id: accepted.placeOf(message.id),
};

/// Which acceptances only repeat the report card right above them. Another
/// message between the two, as the filter shows them, makes them far apart.
class ManagementRoomAccepted {
  ManagementRoomAccepted(
    List<ManagementRoomMessage> messages,
    ManagementAssignment? Function(String? id) worker,
  ) {
    final last = managementRoomLastReports(messages, worker);
    for (var at = 1; at < messages.length; at++) {
      final (card, message) = (messages[at - 1], messages[at]);
      if (message.event != ManagementAssignmentState.accepted ||
          message.assignmentId == null ||
          last[message.assignmentId] != card.id) {
        continue;
      }
      _below.add(message.id);
      final item = worker(message.assignmentId);
      final words = message.text.trim();
      if (ManagementWorkEvidence.of(item) &&
          // The Host may cut what it tells about the work.
          words.startsWith(item!.acceptedEvidence!.trim()) &&
          message.citations.isEmpty &&
          message.files.isEmpty) {
        _cards[message.id] = card.id;
        _words[card.id] = words;
      }
    }
  }
  final _below = <String>{};
  final _cards = <String, String>{};
  final _words = <String, String>{};

  /// Whether the card says it, so the message does not show.
  bool hides(String id) => _cards.containsKey(id);

  /// Whether the report is right above it, so nothing has to lead there.
  bool isBelow(String id) => _below.contains(id);

  /// Where a message shows: in the card, or in its own place.
  String placeOf(String id) => _cards[id] ?? id;

  /// All that was said with the acceptance, for the card.
  String? wordsOn(String card) => _words[card];
}
