import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_chat_find.dart';
import 'management_follow_scroll.dart';
import 'management_localizations.dart';
import 'management_room_working.dart';
import 'management_rooms_controller.dart';
import 'management_transcript_scroll.dart';
import 'management_transcript_view.dart';

/// How a message is shown in the group chat.
typedef ManagementRoomMessageLook = ({
  /// The last entry of its worker, which offers what can be done with it now.
  bool newest,

  /// Its worker works on it.
  bool open,

  /// It was just looked for.
  bool marked,
});

/// The messages of the group chat and what is being said right now. It draws
/// itself again only when they change, not with every key in the composer.
class ManagementRoomMessages extends StatefulWidget {
  const ManagementRoomMessages({
    super.key,
    required this.controller,
    required this.builder,
    this.covered,
    this.touch = false,
  });
  final ManagementRoomsController controller;
  final bool touch;

  /// Whether something else is shown over them, so nobody reads them.
  final bool Function()? covered;
  final Widget Function(
    ManagementRoomMessage message,
    ManagementRoomMessageLook look,
  )
  builder;

  @override
  State<ManagementRoomMessages> createState() => ManagementRoomMessagesState();
}

class ManagementRoomMessagesState extends State<ManagementRoomMessages> {
  late final _place = ManagementTranscriptScroll(
    followsEnd: () => _follows,
    saveFollowsEnd: _setFollows,
    saveOffset: (_) => markRead(),
    railKeyOf: _railKeyOf,
  );
  bool _follows = true;

  /// The newest message when the reader left the end. What comes later is
  /// added below it, so nothing above moves.
  String? _left;
  List<ManagementRoomMessage> _messages = const [];
  String? _project;
  String? _worktree;
  String? _marked;
  Timer? _markTimer;

  ManagementRoomsController get _rooms => widget.controller;

  @override
  void initState() {
    super.initState();
    _project = _rooms.project;
    _worktree = _rooms.worktree;
    _rooms.addListener(_changed);
    markRead();
  }

  @override
  void didUpdateWidget(ManagementRoomMessages old) {
    super.didUpdateWidget(old);
    if (identical(old.controller, widget.controller)) return;
    old.controller.removeListener(_changed);
    _rooms.addListener(_changed);
  }

  @override
  void dispose() {
    _rooms.removeListener(_changed);
    _markTimer?.cancel();
    _place.dispose();
    super.dispose();
  }

  void _changed() {
    if (_rooms.project != _project || _rooms.worktree != _worktree) {
      _project = _rooms.project;
      _worktree = _rooms.worktree;
      toEnd();
    }
    setState(() {});
    markRead();
  }

  void _setFollows(bool value) {
    if (value == _follows) return;
    _follows = value;
    if (value) {
      // What was added below joins the rest.
      setState(() => _left = null);
    } else {
      _left = _messages.lastOrNull?.id;
    }
  }

  void markRead() {
    if (widget.covered?.call() ?? false) return;
    final after = _place.position?.extentAfter ?? 0;
    if (_follows || after < ManagementFollowPhysics.jumpDistance) {
      _rooms.markRead();
    }
  }

  /// Follows the newest message again.
  void toEnd() {
    _place
      ..stopShowing()
      ..jumpToLatest();
  }

  /// Goes to a message that is loaded.
  void show(String id, {bool mark = true}) {
    _place.show(
      () => mounted ? _place.rowKeys.indexOf(id) : -1,
      onThere: () {
        if (_place.atEnd) _place.setFollowing(true);
        if (!mark) return;
        setState(() => _marked = id);
        _markTimer?.cancel();
        _markTimer = Timer(const Duration(seconds: 2), () {
          if (mounted) setState(() => _marked = null);
        });
      },
    );
  }

  static bool _mine(ManagementRoomMessage message) =>
      message.author == ManagementRoomAuthor.user;

  String? _railKeyOf(int row) {
    for (var at = math.min(row, _messages.length - 1); at >= 0; at--) {
      if (_mine(_messages[at])) return _messages[at].id;
    }
    return null;
  }

  @override
  Widget build(BuildContext context) {
    final messages = _messages = _rooms.messages;
    // Which project the words will belong to is known when they are posted.
    final live = _rooms.showsAll
        ? _rooms.live
        : const <ManagementRoomLiveReply>[];
    if (messages.isEmpty && live.isEmpty) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: ManagementText(
            !_rooms.loaded
                ? 'Loading…'
                : !_rooms.showsAll
                ? 'Nothing was written about this project yet.'
                : 'Write @ to choose a Bot or a worker. Work they start and finish appears here.',
            textAlign: TextAlign.center,
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ),
      );
    }
    final keys = [
      for (final message in messages) message.id,
      for (final reply in live) 'live-${reply.botId}',
    ];
    _place.rowKeys = keys;
    final places = {for (final (index, key) in keys.indexed) key: index};
    final left = _left == null ? -1 : places[_left] ?? -1;
    final split = left < 0 ? messages.length : left + 1;
    final newest = <String, String>{
      for (final message in messages)
        if (message.assignmentId case final worker?) worker: message.id,
    };
    final open = managementRoomOpenMessages(messages);

    Widget row(int index) {
      final key = keys[index];
      final message = index < messages.length ? messages[index] : null;
      return Padding(
        key: ValueKey(key),
        padding: const EdgeInsets.only(bottom: 12),
        child: Align(
          heightFactor: 1,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 760),
            child: SizedBox(
              width: double.infinity,
              child: ManagementRowAnchor(
                id: key,
                anchors: _place.anchors,
                marked: false,
                child: message == null
                    ? ManagementRoomLiveEntry(
                        reply: live[index - messages.length],
                        touch: widget.touch,
                      )
                    : widget.builder(message, (
                        newest: newest[message.assignmentId] == key,
                        open: open.contains(key),
                        marked: key == _marked,
                      )),
              ),
            ),
          ),
        ),
      );
    }

    int? place(Key key) => key is ValueKey<String> ? places[key.value] : null;

    return ManagementTranscriptView(
      scroll: _place,
      id: 'room',
      hangsAtEnd: true,
      top: 12,
      bottom: 0,
      hasOlder: split > 0,
      nearStart: 400,
      onNearStart: () => unawaited(_rooms.loadOlder()),
      news: () => split < messages.length || live.isNotEmpty,
      rail: [
        for (final message in messages)
          if (_mine(message) && message.text.isNotEmpty)
            (key: message.id, text: message.text),
      ],
      onRail: (id) => show(id, mark: false),
      older: SliverChildBuilderDelegate(
        (context, index) => row(split - 1 - index),
        childCount: split,
        findChildIndexCallback: (key) => switch (place(key)) {
          final at? when at < split => split - 1 - at,
          _ => null,
        },
      ),
      newer: SliverChildBuilderDelegate(
        (context, index) => row(split + index),
        childCount: keys.length - split,
        findChildIndexCallback: (key) => switch (place(key)) {
          final at? when at >= split => at - split,
          _ => null,
        },
      ),
    );
  }
}
