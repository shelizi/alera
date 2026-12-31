import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';

import 'management_room_history.dart';

/// How far the user has read, by project, and what is new for them.
class ManagementRoomReadMarks {
  ManagementRoomReadMarks({
    required this.client,
    required this.readInAll,
    required this.readIn,
    required this.unreadShown,
  });

  final ManagementAgentClient Function() client;

  /// Up to where the Host has it as read, in the whole chat and in a project.
  final int Function() readInAll;
  final int Function(String project) readIn;

  /// How many messages of the view shown are new, as the Host counts them.
  final int Function() unreadShown;

  /// What was shown up to here, by project, until the Host confirms it. The
  /// whole chat has the empty project.
  final _seen = <String, int>{};

  /// What was read in one project alone is not new in the whole either.
  int _readOf(String project) => [
    readInAll(),
    readIn(project),
    _seen[''] ?? 0,
    _seen[project] ?? 0,
  ].reduce(math.max);

  bool _isUnread(ManagementRoomMessage message) =>
      message.author != ManagementRoomAuthor.user &&
      message.sequence > _readOf(message.projectId);

  /// The oldest of [messages] that nobody has seen.
  String? firstUnread(List<ManagementRoomMessage> messages) =>
      unreadShown() == 0 ? null : messages.where(_isUnread).firstOrNull?.id;

  /// Reads back until a message is there that was seen before.
  Future<void> reachRead(ManagementRoomHistory history) async {
    if (unreadShown() == 0) return;
    for (var page = 0; page < history.maxPages(); page++) {
      final first = history.messages.firstOrNull;
      if (!history.hasMore || history.closed || first == null) return;
      if (first.sequence <= _readOf(first.projectId)) return;
      await history.loadOlder();
      if (history.messages.firstOrNull?.sequence == first.sequence) return;
    }
  }

  /// Everything up to [last] was seen in [project], which is empty for the
  /// whole chat.
  void markRead(String project, ManagementRoomMessage last) {
    final read = project == '' ? readInAll() : readIn(project);
    final seen = last.sequence;
    if (unreadShown() == 0 || seen <= math.max(read, _seen[project] ?? 0)) {
      return;
    }
    _seen[project] = seen;
    unawaited(
      client()
          .markRoomRead(project, seen)
          .then<void>(
            (_) {},
            // Asked again with the next look.
            onError: (Object _) {
              if (_seen[project] == seen) _seen.remove(project);
            },
          ),
    );
  }
}
