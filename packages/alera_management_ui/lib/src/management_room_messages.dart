import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_chat_find.dart';
import 'management_close_question.dart';
import 'management_follow_scroll.dart';
import 'management_localizations.dart';
import 'management_room_accepted.dart';
import 'management_room_stamp.dart';
import 'management_room_working.dart';
import 'management_rooms_controller.dart';
import 'management_transcript_scroll.dart';
import 'management_transcript_view.dart';
import 'management_unread_line.dart';

/// How a message is shown in the group chat.
typedef ManagementRoomMessageLook = ({
  /// The last entry of its worker, which offers what can be done with it now.
  bool newest,

  /// The last report of its worker.
  bool report,

  /// Its worker works on it.
  bool open,

  /// It was just looked for.
  bool marked,

  /// What the lead said when it accepted this report, which does not show as a
  /// message of its own.
  String? accepted,

  /// The report it accepts is right above it.
  bool belowReport,
});

/// The messages of the group chat and what is being said right now. It draws
/// itself again only when they change, not with every key in the composer.
class ManagementRoomMessages extends StatefulWidget {
  const ManagementRoomMessages({
    super.key,
    required this.controller,
    required this.builder,
    required this.places,
    this.covered,
    this.touch = false,
  });
  final ManagementRoomsController controller;
  final bool touch;

  /// Where someone read further up, kept while this is closed.
  final ManagementPlaces places;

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
    saveOffset: (_) => _look(),
    railKeyOf: _railKeyOf,
  );
  bool _follows = true;

  /// The message at which the rows are split. What comes later is added below
  /// it, so nothing above moves.
  String? _left;

  /// The newest message when the reader left the end.
  String? _known;

  /// The first message nobody had seen when the group chat was opened.
  String? _unreadFrom;

  /// The place to read on from is not on screen yet.
  bool _arriving = true;

  /// Nothing is shown before that, as after opening.
  bool _blank = true;
  bool _placing = false;
  int _arrival = 0;

  /// The end was followed until nobody could see it any more.
  bool _held = false;
  bool _wasSeen = false;

  /// The Host could not say what is new when this was opened.
  bool _blind = false;
  bool _onScreen = true;
  bool _uncovered = true;
  bool _looking = false;
  String? _lowest;
  Timer? _readTimer;
  late final AppLifecycleListener _lifecycle;
  List<ManagementRoomMessage> _messages = const [];
  String? _project;
  String? _worktree;
  String? _marked;
  Timer? _markTimer;

  ManagementRoomsController get _rooms => widget.controller;

  /// For what was loaded just now and is not drawn yet.
  ManagementRoomAccepted get _accepted =>
      ManagementRoomAccepted(_rooms.messages, _rooms.worker);

  /// The message below the line about what is new. A hidden one has no place
  /// for it.
  String? _lineAt(String? unread) {
    if (unread == null || !_accepted.hides(unread)) return unread;
    final messages = _rooms.messages;
    final at = messages.indexWhere((message) => message.id == unread);
    return messages.elementAtOrNull(at + 1)?.id;
  }

  @override
  void initState() {
    super.initState();
    _project = _rooms.project;
    _worktree = _rooms.worktree;
    _rooms.addListener(_changed);
    _onScreen = _shows(WidgetsBinding.instance.lifecycleState);
    _lifecycle = AppLifecycleListener(
      onStateChange: (state) {
        _onScreen = _shows(state);
        attend();
      },
    );
  }

  static bool _shows(AppLifecycleState? state) =>
      state == null ||
      state == AppLifecycleState.resumed ||
      state == AppLifecycleState.inactive;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Another page or tab may be shown over it.
    _uncovered = Visibility.of(context) && TickerMode.valuesOf(context).enabled;
    attend();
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
    _lifecycle.dispose();
    if (_readTimer?.isActive ?? false) _rooms.markRead(_lowest);
    _readTimer?.cancel();
    _markTimer?.cancel();
    _place.dispose();
    super.dispose();
  }

  void _changed() {
    if (_rooms.project != _project || _rooms.worktree != _worktree) {
      _project = _rooms.project;
      _worktree = _rooms.worktree;
      _place
        ..stopShowing()
        ..stays = false;
      _arrived();
      _arriving = _blank = _follows = true;
      _held = false;
      _left = _known = _unreadFrom = null;
      // What was there before shows until the new messages are read. They must
      // not move it before it is known where reading goes on.
      if (_rooms.messages.lastOrNull case final last?
          when !_rooms.loaded && widget.places.room(_view) == null) {
        _blank = _follows = false;
        _left = _known = last.id;
      }
    }
    attend();
    setState(() {});
  }

  String get _view => '${_rooms.project}|${_rooms.worktree ?? ''}';

  bool get _seen =>
      _onScreen && _uncovered && !(widget.covered?.call() ?? false);

  /// Called when it may have come into view or gone out of it. Out of view
  /// nothing scrolls and nothing is read.
  void attend() {
    final seen = _seen;
    if (!seen) {
      if (_follows && !_arriving) {
        _held = true;
        _follows = false;
        _left = _known = _messages.lastOrNull?.id;
      }
    } else if (_held) {
      _held = false;
      _arriving = true;
    } else if (!_wasSeen && !_arriving) {
      _unreadFrom = _lineAt(_rooms.firstUnread);
    }
    _wasSeen = seen;
    if (!seen) return;
    if (_blind && !_rooms.missesRead) {
      _blind = false;
      if (_follows) _arriving = true;
    }
    if (_arriving && !_placing && _rooms.loaded && _rooms.knowsRead) {
      _placing = true;
      unawaited(_arrive(++_arrival));
    }
    _look();
  }

  /// How much of what is new shows below the last message that was seen: the
  /// line that tells about it.
  static const _newInView = 36.0;

  /// Goes on where reading stopped: further up, or at the last message that was
  /// seen, with the new ones below it.
  Future<void> _arrive(int arrival) async {
    bool current() => mounted && arrival == _arrival;
    if (!widget.places.isReady) await widget.places.ready;
    if (!current()) return;
    final saved = widget.places.room(_view);
    var (id, bottom) = (saved?.id, saved?.bottom);
    if (id != null && !await _rooms.reach(id)) id = null;
    if (!current()) return;
    await _rooms.reachRead();
    if (!current()) return;
    final messages = _rooms.messages;
    final unread = _rooms.firstUnread;
    final at = messages.indexWhere((message) => message.id == unread);
    if (id == null && at >= 0) {
      id = _accepted.placeOf(messages[math.max(0, at - 1)].id);
      bottom = at == 0 ? null : double.infinity;
    }
    setState(() {
      _blind = _rooms.missesRead;
      _unreadFrom = _lineAt(unread);
      _follows = id == null;
      _left = id;
      _known = messages.lastOrNull?.id;
    });
    if (id == null) {
      _place.jumpToLatest();
      setState(_arrived);
      return _look();
    }
    _place.placeAt(
      id,
      bottom,
      below: _newInView,
      still: current,
      onThere: () {
        setState(_arrived);
        if (_place.atEnd) {
          _place.setFollowing(true);
        } else {
          _place.updateJump();
        }
        _look();
      },
    );
  }

  void _arrived() {
    _arrival++;
    _arriving = _placing = _blank = _held = false;
  }

  /// Remembers what is on screen after the next frame.
  void _look() {
    if (_looking) return;
    _looking = true;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        _looking = false;
        if (!mounted || _arriving || !_seen) return;
        final top = _follows ? null : _place.topRow;
        widget.places.setRoom(_view, top);
        final after = _place.position?.extentAfter ?? 0;
        if (_follows || after < ManagementFollowPhysics.jumpDistance) {
          _readTimer?.cancel();
          return _rooms.markRead();
        }
        final lowest = _place.lowestRow;
        if (lowest == null || lowest == _lowest) return;
        _lowest = lowest;
        // Not with every step of the wheel.
        _readTimer?.cancel();
        _readTimer = Timer(
          const Duration(milliseconds: 300),
          () => _rooms.markRead(_lowest),
        );
      })
      ..ensureVisualUpdate();
  }

  void _setFollows(bool value) {
    if (value == _follows) return;
    _follows = value;
    if (value) {
      // What was added below joins the rest.
      setState(() => _left = _known = null);
    } else {
      _left = _known = _messages.lastOrNull?.id;
    }
  }

  /// Follows the newest message again.
  void toEnd() {
    setState(() {
      _arrived();
      _unreadFrom = null;
    });
    _place
      ..stopShowing()
      ..jumpToLatest();
  }

  /// Goes to a message that is loaded.
  void show(String message, {bool mark = true}) {
    final id = _accepted.placeOf(message);
    setState(_arrived);
    _place
      ..stays = false
      ..show(
        () => mounted ? _place.rowKeys.indexOf(id) : -1,
        onThere: () {
          if (_place.atEnd) _place.setFollowing(true);
          if (mark) _mark(id);
        },
      );
  }

  /// Goes to a message that is loaded, however far away, and stays there while
  /// others are written.
  void stayAt(String message) {
    final id = _accepted.placeOf(message);
    setState(_arrived);
    _place.stays = true;
    if (_place.knows(id)) {
      return _place.show(
        () => mounted ? _place.rowKeys.indexOf(id) : -1,
        onThere: () => _mark(id),
      );
    }
    // Scrolling there would build every message on the way.
    setState(() {
      _follows = false;
      _left = id;
      _known = _rooms.messages.lastOrNull?.id;
    });
    final arrival = _arrival;
    _place.placeAt(
      id,
      null,
      still: () => mounted && arrival == _arrival,
      onThere: () {
        _place.updateJump();
        _mark(id);
        _look();
      },
    );
  }

  void _mark(String id) {
    setState(() => _marked = id);
    _markTimer?.cancel();
    _markTimer = Timer(const Duration(seconds: 2), () {
      if (mounted) setState(() => _marked = null);
    });
  }

  static bool _mine(ManagementRoomMessage message) =>
      message.author == ManagementRoomAuthor.user;

  String? _railKeyOf(int row) {
    for (var at = math.min(row, _messages.length - 1); at >= 0; at--) {
      if (_mine(_messages[at])) {
        return managementRoomQuestionForCardAnswer(
              _messages,
              _messages[at].id,
            )?.id ??
            _messages[at].id;
      }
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
    final accepted = _accepted;
    final newest = managementRoomNewest(messages, accepted);
    final reports = managementRoomLastReports(messages, _rooms.worker);
    final open = managementRoomOpenMessages(messages);

    Widget row(int index) {
      final key = keys[index];
      final message = index < messages.length ? messages[index] : null;
      // It keeps its row, so nothing else moves and reading goes on from it.
      if (accepted.hides(key)) {
        return Padding(
          key: ValueKey(key),
          padding: EdgeInsets.zero,
          child: ManagementRowAnchor(
            id: key,
            anchors: _place.anchors,
            marked: false,
            child: const SizedBox(width: double.infinity),
          ),
        );
      }
      if (message != null &&
          managementRoomQuestionForCardAnswer(messages, message.id) != null) {
        return Padding(
          key: ValueKey(key),
          padding: EdgeInsets.zero,
          child: ManagementRowAnchor(
            id: key,
            anchors: _place.anchors,
            marked: false,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (key == _unreadFrom)
                  const ManagementUnreadLine(
                    key: Key('management-room-unread'),
                  ),
                const SizedBox(width: double.infinity),
              ],
            ),
          ),
        );
      }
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
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (key == _unreadFrom)
                      const ManagementUnreadLine(
                        key: Key('management-room-unread'),
                      ),
                    message == null
                        ? ManagementRoomLiveEntry(
                            reply: live[index - messages.length],
                            touch: widget.touch,
                          )
                        : widget.builder(message, (
                            newest: newest[message.assignmentId] == key,
                            report: reports[message.assignmentId] == key,
                            open: open.contains(key),
                            marked: key == _marked,
                            accepted: accepted.wordsOn(key),
                            belowReport: accepted.isBelow(key),
                          )),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    }

    int? place(Key key) => key is ValueKey<String> ? places[key.value] : null;

    final view = ManagementTranscriptView(
      scroll: _place,
      stampOf: (key) => switch (places[key]) {
        final at? when at < messages.length => managementRoomStamp(
          _rooms,
          messages[at],
        ),
        _ => null,
      },
      id: 'room',
      hangsAtEnd: true,
      top: 12,
      bottom: 0,
      hasOlder: split > 0,
      nearStart: 400,
      onNearStart: () => unawaited(_rooms.loadOlder()),
      news: () =>
          live.isNotEmpty ||
          _known != null && messages.lastOrNull?.id != _known ||
          _rooms.firstUnread != null,
      rail: [
        for (final message in messages)
          if (_mine(message) &&
              message.text.isNotEmpty &&
              managementRoomQuestionForCardAnswer(messages, message.id) == null)
            (
              key: message.id,
              text: managementOwnAnswerWords(context, message.text),
            ),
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
    return Opacity(opacity: _blank ? 0 : 1, child: view);
  }
}
