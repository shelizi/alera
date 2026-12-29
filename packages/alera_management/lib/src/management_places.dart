import 'dart:async';
import 'dart:convert';

typedef ManagementRoomPlaceSeen = ({String id, double bottom});

/// The uppermost message on screen, how far below the upper edge it ended, and
/// the newest message there was. [length] tells whether that one has grown.
typedef ManagementChatPlaceSeen = ({
  String message,
  double bottom,
  String last,
  int length,

  /// The newest message was followed.
  bool ended,
});

/// Keeps the places over a restart of the app. They hold no words of a chat.
abstract interface class ManagementPlaceStore {
  FutureOr<String?> load();
  FutureOr<void> save(String places);
}

/// Where someone was in each chat when they looked at it last.
class ManagementPlaces {
  ManagementPlaces() : _kept = _KeptPlaces(), _view = '';

  /// For a second view, which reads the group chat on its own.
  ManagementPlaces.beside(ManagementPlaces other)
    : _kept = other._kept,
      _view = '${other._view}beside|';

  final _KeptPlaces _kept;
  final String _view;

  /// Until then a place of an earlier start may still turn up.
  Future<void> get ready => _kept.ready;
  bool get isReady => _kept.isReady;
  void keepIn(ManagementPlaceStore store) => _kept.keepIn(store);

  ManagementRoomPlaceSeen? room(String shown) => _kept.rooms['$_view$shown'];
  void setRoom(String shown, ManagementRoomPlaceSeen? place) =>
      _kept.set(_kept.rooms, '$_view$shown', place);

  ManagementChatPlaceSeen? chat(String id) => _kept.chats[id];
  void setChat(String id, ManagementChatPlaceSeen? place) =>
      _kept.set(_kept.chats, id, place);

  Future<void> save() => _kept.save();
  void clear() => _kept.clear();
}

class _KeptPlaces {
  static const _maxPlaces = 100;
  static const _saveAfter = Duration(milliseconds: 500);

  final rooms = <String, ManagementRoomPlaceSeen>{};
  final chats = <String, ManagementChatPlaceSeen>{};
  ManagementPlaceStore? _store;
  Timer? _timer;

  Future<void> ready = Future.value();
  bool isReady = true;

  void keepIn(ManagementPlaceStore store) {
    _store = store;
    isReady = false;
    ready = _load(store);
  }

  Future<void> _load(ManagementPlaceStore store) async {
    try {
      if (await store.load() case final saved?) _restore(jsonDecode(saved));
    } on Object {
      // The chats start at what is unread then.
    } finally {
      isReady = true;
    }
  }

  void _restore(Object? saved) {
    if (saved case {
      'rooms': final Map savedRooms,
      'chats': final Map savedChats,
    }) {
      for (final MapEntry(:key, :value) in savedRooms.entries) {
        if ((key, value) case (
          final String key,
          {'id': final String id, 'bottom': final num bottom},
        )) {
          rooms.putIfAbsent(key, () => (id: id, bottom: bottom.toDouble()));
        }
      }
      for (final MapEntry(:key, :value) in savedChats.entries) {
        if ((key, value) case (
          final String key,
          {
            'message': final String message,
            'bottom': final num bottom,
            'last': final String last,
            'length': final int length,
            'ended': final bool ended,
          },
        )) {
          chats.putIfAbsent(
            key,
            () => (
              message: message,
              bottom: bottom.toDouble(),
              last: last,
              length: length,
              ended: ended,
            ),
          );
        }
      }
    }
  }

  void set<T extends Object>(Map<String, T> places, String key, T? place) {
    if (places[key] == place) return;
    places.remove(key);
    if (place != null) places[key] = place;
    if (places.length > _maxPlaces) places.remove(places.keys.first);
    if (_store != null) _timer ??= Timer(_saveAfter, () => unawaited(save()));
  }

  Future<void> save() async {
    _timer?.cancel();
    _timer = null;
    // Saving before it is read would forget the others.
    await ready;
    try {
      await _store?.save(
        jsonEncode({
          'rooms': {
            for (final MapEntry(:key, :value) in rooms.entries)
              key: {'id': value.id, 'bottom': value.bottom},
          },
          'chats': {
            for (final MapEntry(:key, :value) in chats.entries)
              key: {
                'message': value.message,
                'bottom': value.bottom,
                'last': value.last,
                'length': value.length,
                'ended': value.ended,
              },
          },
        }),
      );
    } on Object {
      // It is only a convenience of the next start.
    }
  }

  void clear() {
    _timer?.cancel();
    _timer = null;
    rooms.clear();
    chats.clear();
  }
}
