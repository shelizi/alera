import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/management_client.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/application/web_account_session.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_access.g.dart';

/// What the Host currently lets this browser see and do with Bots.
typedef ManagementScope = ({
  /// Null until the Host confirmed access, and again when it takes it back.
  ManagementJson? access,

  /// Whether requests can be made right now.
  bool connected,

  /// Explains a missing [access] or connection.
  String message,
});

extension ManagementScopeNotice on ManagementScope {
  /// Whether the Host does not answer at the moment.
  /// With [connected] still true after the first unanswered check.
  bool get isSlow => message == mobileManagementSlowMessage;

  String get offlineMessage =>
      isSlow ? message : 'Disconnected · cached history only';
}

/// Whether the account says that this browser may not reach the Host anymore.
/// A Host that is only offline is a 404.
bool _isRevoked(Object? error) =>
    error is AleraCloudException && error.statusCode == 403;

/// Unsent text and attachments, kept while other pages are shown. They go with
/// the access or the session.
class ManagementDrafts {
  ManagementDrafts({ManagementPlaceStore? places}) {
    if (places != null) bots.places.keepIn(places);
  }

  final bots = ManagementSessionMemory();
  ManagementPlaces get places => bots.places;

  /// The group chat page. A chat open there and in Bots has one draft.
  late final room = ManagementSessionMemory.beside(bots)..selectedRoom = '';

  /// The unsent text of the group chat and of every conversation.
  Map<String, Object?> get texts => {
    'room': bots.roomDraft,
    'chats': bots.unsentTexts,
  };

  void restoreTexts(Object saved) {
    final texts = saved as Map<String, Object?>;
    bots.roomDraft = texts['room']! as String;
    for (final MapEntry(:key, :value)
        in (texts['chats']! as Map<String, Object?>).entries) {
      bots.saveDraft(key, value! as String);
    }
  }

  void clear() {
    bots.clear();
    room
      ..clear()
      ..selectedRoom = '';
  }
}

/// A reload goes on where someone was in the chats.
class _PagePlaces(final PageStateStore _store, final String _runtimeId)
    implements ManagementPlaceStore {
  String get _key => 'places/$_runtimeId';

  @override
  String? load() => _store.restore(_key, (saved) => saved as String);

  @override
  void save(String places) => _store.write(_key, places);
}

@Riverpod(keepAlive: true)
ManagementDrafts managementDrafts(Ref ref, String runtimeId) {
  ref.watch(webAccountControllerProvider);
  final drafts = ManagementDrafts(
    places: _PagePlaces(ref.read(pageStateStoreProvider), runtimeId),
  );
  final work = ref.read(pageWorkProvider);
  final store = ref.read(pageStateStoreProvider);
  drafts.bots.keepWaitingIn(_PageWaiting(store, runtimeId), owner: runtimeId);
  ref
    // Also the Hosts that were left: their drafts must survive a reload too.
    ..onDispose(
      work.keeper(() => store.write('messages/$runtimeId', drafts.texts)),
    )
    ..onDispose(work.watch(() => drafts.bots.hasUnsentText, lost: false))
    ..onDispose(work.watch(() => drafts.bots.hasUnsentWork))
    ..onDispose(drafts.bots.stopKeepingWaiting)
    ..onDispose(drafts.places.clear)
    ..onDispose(drafts.clear);
  ref.watch(pageStateStoreProvider).restore('messages/$runtimeId', (saved) {
    drafts.restoreTexts(saved);
    return drafts;
  });
  return drafts;
}

/// Asks the Host for management access and keeps asking while a page shows it.
/// Bots and the group chat never talk to the Host around it.
@riverpod
class ManagementAccess extends _$ManagementAccess {
  static const _checkTimeout = Duration(seconds: 10);

  final _roomChanges = StreamController<String?>.broadcast();
  final _sessionChanges = StreamController<String?>.broadcast();
  final _botChanges = StreamController<String?>.broadcast();
  WebAccountSession? _session;
  MobileRuntimeClient? _client;
  MobileRuntimeClient? _authorized;
  ManagementJson? _access;
  Timer? _timer;
  bool _checking = false;

  /// Whether access changed after the running check was sent.
  bool _outdated = false;

  /// Whether the Host told of a change that no answer covers yet.
  bool _changed = false;
  int _misses = 0;

  /// Projects whose messages changed, and null when any may have.
  Stream<String?> get roomChanges => _roomChanges.stream;

  /// Conversations that changed, and null when any may have.
  Stream<String?> get sessionChanges => _sessionChanges.stream;

  /// Conversations of Bots that changed, and null when the Bots did or
  /// anything may have.
  Stream<String?> get botChanges => _botChanges.stream;

  /// Kept while the Host is away, so that the open group chat keeps its header.
  bool get supportsRoom => _supportsRoom;
  bool _supportsRoom = false;

  /// Uses whichever connection is authorized at the time of a request, so it
  /// outlives a reconnect.
  late final client = MobileBotsClient(_request, () => _access);

  @override
  ManagementScope build(String runtimeId) {
    final session = ref.watch(webAccountControllerProvider);
    if (!identical(session, _session)) {
      _session = session;
      _access = null;
      _supportsRoom = false;
    }
    final connection = ref.watch(hostConnectionProvider(runtimeId));
    final client = _client = connection.isLoading || connection.hasError
        ? null
        : connection.value;
    if (client != null) {
      _supportsRoom = client.runtimeCapabilities.contains(
        mobileRoomsCapability,
      );
    }
    _authorized = null;
    _misses = 0;
    // A request must not outlive the page that asked for it.
    ref.onDispose(() => _authorized = null);
    if (_isRevoked(connection.error)) {
      _access = null;
      // Other providers cannot change while this one is built.
      unawaited(
        Future.microtask(() {
          if (ref.mounted) _withdraw();
        }),
      );
    }
    if (client != null) {
      final events = client.events.listen((event) {
        if (event.name == 'roomsChanged') {
          _roomChanges.add(event.payload['projectId'] as String?);
        } else if (event.name == 'managementSessionChanged') {
          final chat = event.payload['managementSessionId'] as String?;
          _sessionChanges.add(chat);
          _botChanges.add(chat);
        } else if (event.name == 'managementBotsChanged') {
          _botChanges.add(null);
        } else if (event.name == mobileManagementAccessChanged) {
          _outdated = _checking;
          _changed = true;
          unawaited(check());
        }
      }, onError: (Object _) {});
      ref.onDispose(() {
        _timer?.cancel();
        unawaited(events.cancel());
      });
      unawaited(Future.microtask(check));
    }
    return (
      access: _access,
      connected: false,
      message: 'Checking management access...',
    );
  }

  void _withdraw() {
    _access = null;
    _authorized = null;
    ref.read(managementDraftsProvider(runtimeId)).clear();
    ref.read(openChatsProvider(runtimeId).notifier).closeFiles();
  }

  Future<void> check() async {
    final client = _client;
    if (_checking || client == null || !ref.mounted) return;
    if (!client.runtimeCapabilities.contains(mobileManagementCapability)) {
      _withdraw();
      _publish('Update Alera on the computer to use this here.');
      return;
    }
    _timer?.cancel();
    _checking = true;
    _outdated = false;
    var answered = false;
    final askedAt = DateTime.now().toUtc();
    try {
      final access = verifiedMobileManagementAccess(
        await client.request(
          'mobile.management.access',
          const {},
          _checkTimeout,
        ),
      );
      if (!ref.mounted || !identical(client, _client)) return;
      answered = true;
      _misses = 0;
      _changed = _outdated;
      if (access['enabled'] != true) {
        _withdraw();
        _publish(mobileManagementDisabledMessage);
        return;
      }
      final reconnected = !identical(_authorized, client);
      _access = mobileManagementAccessAt(access, client.runtimeCapabilities);
      _authorized = client;
      _publish('');
      // Whatever happened in the meantime was missed.
      if (reconnected) {
        _roomChanges.add(null);
        _sessionChanges.add(null);
        _botChanges.add(null);
      }
    } on Object catch (error) {
      if (!ref.mounted || !identical(client, _client)) return;
      if (mobileManagementOnlySlow(
        error,
        authorized: identical(_authorized, client) && client.isConnectionUsable,
        changed: _changed,
        misses: _misses,
        askedAt: askedAt,
        lastReceivedAt: () => client.lastActivityAt,
      )) {
        _misses++;
        _publish(mobileManagementSlowMessage);
        return;
      }
      if (!client.isConnectionUsable || mobileManagementUnanswered(error)) {
        // Silence says nothing about access. Nothing can be sent until the Host
        // agrees again, but what was read and typed stays.
        _authorized = null;
        _publish(mobileManagementSlowMessage);
        return;
      }
      // The browser may have been revoked, so nothing private stays on screen.
      _withdraw();
      _publish('Management access could not be verified.');
    } finally {
      _checking = false;
      if (ref.mounted) {
        // A connection or change that arrived meanwhile was turned away above.
        if (_outdated || !identical(client, _client)) {
          unawaited(Future.microtask(check));
        } else {
          _timer = Timer(
            mobileManagementCheckInterval(
              client.runtimeCapabilities,
              answered: answered,
            ),
            () => unawaited(check()),
          );
        }
      }
    }
  }

  void _publish(String message) {
    if (!ref.mounted) return;
    final next = (
      access: _access,
      connected: _authorized != null,
      message: message,
    );
    // The answer is a new object every time, but mostly says the same.
    if (state.connected == next.connected &&
        state.message == next.message &&
        '${state.access}' == '${next.access}') {
      return;
    }
    state = next;
  }

  Future<Object?> _request(
    String type,
    ManagementJson payload,
    Duration timeout,
  ) async {
    const prefix = 'mobile.management.';
    final client = _authorized;
    bool allowed() =>
        client != null &&
        identical(client, _authorized) &&
        type.startsWith(prefix) &&
        mobileManagementAllows(_access, type.substring(prefix.length));
    if (!allowed()) {
      throw ManagementUnanswered(
        'Management session is not authorized on this connection',
      );
    }
    final Object? result;
    try {
      result = await client!.request(type, payload, timeout);
    } catch (error, stack) {
      Error.throwWithStackTrace(mobileManagementFailure(error), stack);
    }
    if (!allowed()) {
      throw ManagementUnanswered(
        'Management request outcome requires verification',
      );
    }
    return result;
  }
}

/// Messages waiting for the Host, kept over a reload of the page. Signing out
/// clears them with everything else that the page keeps.
class _PageWaiting implements ManagementPlaceStore {
  _PageWaiting(this._store, String runtimeId) : _key = 'waiting/$runtimeId';

  final PageStateStore _store;
  final String _key;

  @override
  String? load() => _store.restore(_key, (saved) => saved as String);

  @override
  void save(String value) {
    if (_store.keep(_key, value)) return;
    _store.keep(_key, managementWaitingWithoutFiles(value));
    throw ManagementFilesNotKept();
  }
}
