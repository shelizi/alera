import 'package:alera_management/alera_management.dart';

/// Reads the page before the message [before], or the newest one.
typedef ManagementRoomRead = Future<ManagementRoomPage> Function([int? before]);

/// The messages of one view of the group chat, oldest first, and how they are
/// read page by page.
class ManagementRoomHistory {
  ManagementRoomHistory({
    required this.read,
    required this.maxPages,
    required this.learn,
    required this.changed,
  });

  final ManagementRoomRead read;

  /// Pages read back at most, such as to join what was there before a long
  /// absence.
  final int Function() maxPages;

  /// The workers of a page of older messages. Those known already were read
  /// later, so they win.
  final void Function(List<ManagementAssignment> workers) learn;

  /// Told after older messages were asked for.
  final void Function() changed;

  List<ManagementRoomMessage> messages = const [];
  bool hasMore = false;
  Future<void>? _older;

  /// Counts the views. Whatever was read for an earlier one is dropped.
  int get view => _view;
  int _view = 0;
  bool get closed => _closed;
  bool _closed = false;

  /// Goes to another view, with what was kept of it.
  void restart(List<ManagementRoomMessage>? kept, {bool? more}) {
    _view++;
    messages = kept ?? const [];
    hasMore = more ?? false;
    _older = null;
  }

  void close() => _closed = true;

  /// What was written between the messages that are shown and [page], so that
  /// nobody who reads loses them. Null when that is too much. [asked] is the
  /// view the page was read for.
  Future<List<ManagementRoomMessage>?> missed(
    ManagementRoomPage page, {
    required int asked,
  }) async {
    final known = messages.lastOrNull?.sequence;
    var between = <ManagementRoomMessage>[];
    var (first, more) = (page.messages.firstOrNull?.sequence, page.hasMore);
    for (var pages = 0; ; pages++) {
      if (first == null || !more || known != null && known >= first) {
        return between;
      }
      if (known == null || pages == maxPages()) return null;
      final before = await read(first);
      if (_closed || asked != _view) return null;
      between = [
        for (final message in before.messages)
          if (message.sequence > known) message,
        ...between,
      ];
      learn(before.workers);
      final reached = before.messages.firstOrNull?.sequence;
      if (reached == null || reached >= first) return between;
      (first, more) = (reached, before.hasMore);
    }
  }

  /// Puts the newest [page] in place, with what [missed] found between.
  void take(ManagementRoomPage page, List<ManagementRoomMessage>? between) {
    final first = page.messages.firstOrNull?.sequence;
    // After a very long absence there are still messages in between.
    final gap = between == null;
    final older = [
      if (first != null && !gap)
        for (final message in messages)
          if (message.sequence < first) message,
    ];
    // Written after this page was read.
    final last = page.messages.lastOrNull?.sequence ?? 0;
    final newer = messages.where((message) => message.sequence > last);
    messages = [...older, ...?between, ...page.messages, ...newer];
    if (older.isEmpty) hasMore = page.hasMore;
  }

  Future<void> loadOlder() async {
    final first = messages.firstOrNull;
    if (!hasMore || first == null) return;
    // Whoever asks meanwhile waits for the same messages.
    if (_older case final reading?) return reading;
    final reading = _older = _readOlder(first.sequence);
    await reading;
    if (identical(_older, reading)) _older = null;
  }

  Future<void> _readOlder(int before) async {
    final asked = _view;
    try {
      final page = await read(before);
      if (_closed || asked != _view) return;
      messages = [...page.messages, ...messages];
      hasMore = page.hasMore;
      learn(page.workers);
    } catch (_) {
      // Asked again with the next scroll.
    }
    changed();
  }

  /// Reads back until [there] says so. False when it is too far away, or
  /// cannot be read.
  Future<bool> readBackUntil(bool Function() there) async {
    for (var page = 0; page < maxPages(); page++) {
      if (there()) return true;
      final first = messages.firstOrNull?.sequence;
      if (!hasMore || _closed) return false;
      await loadOlder();
      if (messages.firstOrNull?.sequence == first) return false;
    }
    return there();
  }
}
