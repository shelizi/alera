import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

const mobileManagementCapability = 'mobileManagementAgentV1';
const mobileRoomsCapability = 'mobileManagementRoomsV1';

/// What pages may ask for, by the access it needs. The Host decides the same
/// again; a method missing here fails before it leaves the phone.
const mobileManagementReads = {
  'sessions',
  'sessionStatus',
  'sessionHistory',
  'actionReceipts',
  'events',
  'bots',
  'rooms',
  'roomMessages',
  'toolDetail',
};
const mobileManagementReviews = {'permission', 'actionDecision'};
const mobileManagementControls = {
  'createSession',
  'updateSession',
  'startSession',
  'prompt',
  'cancel',
  'stop',
  'flushHistory',
  'setConfigOption',
  'saveBots',
  'createBotSession',
  'saveBotSchedule',
  'deleteBotSchedule',
  'runBotSchedule',
  'switchAgent',
  'uploadAttachment',
  'rewindSession',
  'forkBotSession',
  'postRoomMessage',
  'cancelRoomMessage',
  'retryRoomMessage',
  'answerRoomQuestion',
  'startRoomWorker',
  'sendRoomMessageNow',
  'markRoomRead',
  'setRoomLead',
  'saveRoomLead',
  // It can start the Agent, so reading is not enough.
  'roomLeadOptions',
  'setRoomLeadOption',
};

/// The identity is independent of a WebSocket object; direct reconnects retain
/// cache, but re-pairing, account changes and different Hosts do not.
typedef MobileManagementHostIdentity = (
  String,
  String,
  String,
  String?,
  String?,
  String?,
  bool,
  DateTime?,
);
MobileManagementHostIdentity mobileManagementIdentity(PairedHostProfile host) =>
    (
      host.id,
      host.runtimeId,
      host.deviceId,
      host.serverPublicKeyB64,
      host.serverCertificateSha256,
      host.accountId,
      host.isRemote,
      host.isRemote ? null : host.pairedAt,
    );

/// What the Host currently lets this phone see and do.
typedef MobileManagementScope = ({
  /// Null until the Host confirmed access, and again when it takes it back.
  ManagementJson? access,
  bool connected,
  bool active,

  /// Changes with every authorized connection.
  Object connection,

  /// Bound to [connection]. It stops working once that connection is gone.
  ManagementAgentClient client,

  /// Projects whose group changed, and null when any may have. It is null for
  /// a Host without groups.
  Stream<String?>? roomChanges,
  bool checking,

  /// Explains a missing [access].
  String message,
  VoidCallback refresh,
});

/// Verifies management access for one paired Host and keeps verifying it while
/// the page is in the foreground. Pages never talk to the Host around it.
class MobileManagementGate extends ConsumerStatefulWidget {
  const MobileManagementGate({
    super.key,
    required this.host,
    required this.memory,
    required this.builder,
    this.capability = mobileManagementCapability,
    this.unsupportedMessage =
        'Update the desktop Host to use Management Agent.',
  });
  final PairedHostProfile host;
  final ManagementSessionMemory memory;
  final String capability;
  final String unsupportedMessage;
  final Widget Function(BuildContext context, MobileManagementScope scope)
  builder;
  @override
  ConsumerState<MobileManagementGate> createState() =>
      MobileManagementGateState();
}

class MobileManagementGateState extends ConsumerState<MobileManagementGate>
    with WidgetsBindingObserver {
  ManagementJson? _access;
  MobileRuntimeClient? _authorizedClient;
  Timer? _timer;
  bool _checking = false;
  bool _foreground = true;
  bool _unsupported = false;
  bool _denied = false;
  String? _error;
  int _epoch = 0;
  final _disconnectedIdentity = Object();
  final _roomChanges = StreamController<String?>.broadcast();
  StreamSubscription<MobileRuntimeEvent>? _events;
  MobileRuntimeClient? _followed;

  /// The groups outlive a connection, so they follow whichever is authorized.
  void _followRooms(MobileRuntimeClient client) {
    if (!identical(_followed, client)) {
      unawaited(_events?.cancel());
      _events = null;
      _followed = client;
      // An older Host has no groups to follow.
      if (!client.runtimeCapabilities.contains(mobileRoomsCapability)) return;
      _events = client.events.listen((event) {
        if (event.name == 'roomsChanged') {
          _roomChanges.add(event.payload['projectId'] as String?);
        }
      }, onError: (Object _) {});
    }
    // Whatever happened in the meantime was missed.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _roomChanges.add(null);
    });
  }

  @override
  void initState() {
    super.initState();
    _foreground =
        WidgetsBinding.instance.lifecycleState == null ||
        WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed;
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => unawaited(_checkAccess()),
    );
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (!mounted) return;
    setState(() {
      _foreground = state == AppLifecycleState.resumed;
      _authorizedClient = null;
      _epoch++;
    });
    _timer?.cancel();
    if (_foreground) unawaited(_checkAccess());
  }

  MobileRuntimeClient? _usableClient() {
    if (!_profileMatches()) return null;
    final state = ref.read(hostConnectionControllerProvider(widget.host.id));
    final client = state.value;
    return !state.isLoading &&
            !state.hasError &&
            client != null &&
            client.isConnectionUsable
        ? client
        : null;
  }

  bool _profileMatches() {
    final profiles = ref.read(pairedHostsControllerProvider);
    if (profiles.hasError) return false;
    final host = profiles.value
        ?.where((h) => h.id == widget.host.id)
        .firstOrNull;
    return host != null &&
        mobileManagementIdentity(host) == mobileManagementIdentity(widget.host);
  }

  void _schedule() {
    _timer?.cancel();
    if (mounted && _foreground) {
      _timer = Timer(
        const Duration(seconds: 3),
        () => unawaited(_checkAccess()),
      );
    }
  }

  Future<void> _checkAccess() async {
    if (!mounted || !_foreground || _checking) return;
    _checking = true;
    final epoch = _epoch;
    try {
      if (!_profileMatches()) {
        if (mounted) {
          setState(() {
            _access = null;
            _authorizedClient = null;
            widget.memory.clear();
            _error = 'The Host identity changed or is no longer available.';
          });
        }
        return;
      }
      final client = _usableClient();
      if (client == null) {
        if (mounted) setState(() => _authorizedClient = null);
        return;
      }
      if (!client.runtimeCapabilities.contains(widget.capability)) {
        if (mounted) {
          setState(() {
            _unsupported = true;
            _authorizedClient = null;
            _access = null;
            widget.memory.clear();
          });
        }
        return;
      }
      final access = managementJson(
        await client.request(
          'mobile.management.access',
          const {},
          const Duration(seconds: 10),
        ),
      );
      if (!mounted ||
          epoch != _epoch ||
          !_foreground ||
          !identical(client, _usableClient())) {
        return;
      }
      final mode = access['mode'];
      final enabled = access['enabled'];
      if (!['disabled', 'readOnly', 'control', 'review'].contains(mode) ||
          enabled != (mode != 'disabled') ||
          access['canControl'] != (mode == 'control' || mode == 'review') ||
          access['canReview'] != (mode == 'review')) {
        throw const FormatException('Invalid management access policy');
      }
      if (!identical(_authorizedClient, client)) _followRooms(client);
      setState(() {
        _access = access;
        _authorizedClient = client;
        _unsupported = false;
        _error = null;
        _denied = enabled != true;
        if (_denied) widget.memory.clear();
      });
    } catch (_) {
      if (mounted && epoch == _epoch) {
        setState(() {
          // A failed authorization check on an otherwise usable transport
          // may be a revoked device. Do not show its previous private cache.
          if (_usableClient() != null) {
            _access = null;
            widget.memory.clear();
          }
          _authorizedClient = null;
          _error = 'Management access could not be verified.';
        });
      }
    } finally {
      _checking = false;
      _schedule();
    }
  }

  bool _allowed(String method) {
    final access = _access;
    if (access == null || access['enabled'] != true) return false;
    if (mobileManagementReads.contains(method)) return true;
    if (mobileManagementReviews.contains(method)) {
      return access['canReview'] == true;
    }
    return access['canControl'] == true &&
        mobileManagementControls.contains(method);
  }

  Future<Object?> _request(
    MobileRuntimeClient? connection,
    String type,
    ManagementJson payload,
    Duration timeout,
  ) async {
    const prefix = 'mobile.management.';
    if (!mounted ||
        !_foreground ||
        connection == null ||
        !identical(_authorizedClient, connection) ||
        !identical(_usableClient(), connection) ||
        !type.startsWith(prefix) ||
        !_allowed(type.substring(prefix.length))) {
      throw StateError(
        'Management session is not authorized on this connection',
      );
    }
    final epoch = _epoch;
    final result = await connection.request(type, payload, timeout);
    if (!mounted ||
        epoch != _epoch ||
        !_foreground ||
        !identical(_authorizedClient, connection) ||
        !identical(_usableClient(), connection) ||
        !_allowed(type.substring(prefix.length))) {
      throw StateError('Management request outcome requires verification');
    }
    return result;
  }

  /// Uses whichever connection is authorized at the time of the request, for
  /// owners that outlive a reconnect.
  ManagementJson? get access => _access;
  Future<Object?> requestCurrent(
    String type,
    ManagementJson payload,
    Duration timeout,
  ) => _request(_authorizedClient, type, payload, timeout);

  @override
  void dispose() {
    _epoch++;
    _timer?.cancel();
    unawaited(_events?.cancel());
    unawaited(_roomChanges.close());
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    // Watch the existing shared authenticated transport; never make another
    // WebSocket or restart an ACP run on reconnect.
    final state = ref.watch(hostConnectionControllerProvider(widget.host.id));
    ref.watch(pairedHostsControllerProvider);
    ref.listen(hostConnectionControllerProvider(widget.host.id), (
      previous,
      next,
    ) {
      if (!identical(previous?.value, next.value) ||
          previous?.isLoading != next.isLoading ||
          previous?.hasError != next.hasError) {
        _epoch++;
        _authorizedClient = null;
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) unawaited(_checkAccess());
        });
      }
    });
    final client = state.value;
    final profileMatches = _profileMatches();
    final connected =
        profileMatches &&
        _foreground &&
        _authorizedClient != null &&
        identical(_authorizedClient, client) &&
        !state.isLoading &&
        !state.hasError &&
        client!.isConnectionUsable;
    final access = profileMatches ? _access : null;
    final connection = connected ? _authorizedClient : null;
    return widget.builder(context, (
      access: access != null && access['enabled'] == true ? access : null,
      connected: connected,
      active: _foreground,
      connection: connection ?? _disconnectedIdentity,
      client: ManagementAgentClient.mobile(
        (type, payload, timeout) =>
            _request(connection, type, payload, timeout),
      ),
      roomChanges:
          _followed?.runtimeCapabilities.contains(mobileRoomsCapability) ??
              false
          ? _roomChanges.stream
          : null,
      checking: _checking,
      message: _unsupported
          ? widget.unsupportedMessage
          : _denied
          ? 'Enable paired mobile management access in the desktop Management Agent settings.'
          : _error ?? 'Checking management access...',
      refresh: () => unawaited(_checkAccess()),
    ));
  }
}

class MobileManagementUnavailable extends StatelessWidget {
  const MobileManagementUnavailable({super.key, required this.scope});
  final MobileManagementScope scope;
  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: const EdgeInsets.all(AleraTokens.spaceXl),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: AleraTokens.spaceMd,
        children: [
          if (scope.checking)
            const CircularProgressIndicator()
          else
            const Icon(Icons.lock_outline, size: AleraTokens.iconLg),
          ManagementText(scope.message, textAlign: TextAlign.center),
          OutlinedButton(
            onPressed: scope.checking ? null : scope.refresh,
            child: const ManagementText('Refresh'),
          ),
        ],
      ),
    ),
  );
}
