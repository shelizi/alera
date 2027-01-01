import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/background_notices/application/background_notice_providers.dart';
import 'package:alera_mobile/src/features/background_notices/application/rooms_in_view.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/management_slow_note.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_web_links.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

export 'package:alera_mobile/src/features/management_agent/domain/mobile_management_policy.dart';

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

  /// Conversations that changed, and null when any may have.
  Stream<String?>? sessionChanges,

  /// Conversations of Bots that changed, and null when the Bots did or
  /// anything may have.
  Stream<String?> botChanges,

  /// Says that an open Agent does something else.
  Stream<Object?>? agentChanges,
  bool checking,

  /// Whether the Host said that it has no such chat or denies this phone.
  bool refused,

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

  /// Whether access changed after the running check was sent.
  bool _outdated = false;

  /// Whether the Host told of a change that no answer covers yet.
  bool _changed = false;
  int _misses = 0;
  bool _foreground = true;
  bool _unsupported = false;
  bool _denied = false;
  String? _error;
  int _epoch = 0;
  final _disconnectedIdentity = Object();
  late final RoomsInView _roomsInView = ref.read(roomsInViewProvider);
  ModalRoute<dynamic>? _route;
  bool _ticking = true;

  /// Whether someone looks at the group chat, so its news need no
  /// notification.
  bool _seesRoom() =>
      mounted &&
      _foreground &&
      _ticking &&
      _authorizedClient != null &&
      _route?.isCurrent != false &&
      widget.memory.selectedRoom != null;
  final _roomChanges = StreamController<String?>.broadcast();
  final _sessionChanges = StreamController<String?>.broadcast();
  final _botChanges = StreamController<String?>.broadcast();
  final _agentChanges = StreamController<Object?>.broadcast();
  StreamSubscription<MobileRuntimeEvent>? _events;
  MobileRuntimeClient? _followed;

  /// The groups outlive a connection, so they follow whichever is authorized.
  void _followRooms(MobileRuntimeClient client) {
    if (!identical(_followed, client)) {
      unawaited(_events?.cancel());
      _events = null;
      _followed = client;
      final hasRooms = client.runtimeCapabilities.contains(
        mobileRoomsCapability,
      );
      _events = client.events.listen((event) {
        if (event.name == 'managementSessionChanged') {
          final chat = event.payload['managementSessionId'] as String?;
          _sessionChanges.add(chat);
          _botChanges.add(chat);
        } else if (event.name == 'managementBotsChanged') {
          _botChanges.add(null);
        } else if (hasRooms && event.name == 'roomsChanged') {
          _roomChanges.add(event.payload['projectId'] as String?);
        } else if (hasRooms && event.name == 'roomAgentsChanged') {
          _agentChanges.add(null);
        } else if (event.name == mobileManagementAccessChanged) {
          _outdated = _checking;
          _changed = true;
          unawaited(_checkAccess());
        }
      }, onError: (Object _) {});
    }
    // Whatever happened in the meantime was missed.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _roomChanges.add(null);
        _sessionChanges.add(null);
        _botChanges.add(null);
      }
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
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
    _ticking = TickerMode.valuesOf(context).enabled;
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (!mounted) return;
    setState(() {
      _foreground = state == AppLifecycleState.resumed;
      _authorizedClient = null;
      _misses = 0;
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

  void _schedule(Duration wait) {
    _timer?.cancel();
    if (mounted && _foreground) {
      _timer = Timer(wait, () => unawaited(_checkAccess()));
    }
  }

  Future<void> _checkAccess() async {
    if (!mounted || !_foreground || _checking) return;
    _checking = true;
    _outdated = false;
    var capabilities = const <String>{};
    var answered = false;
    final epoch = _epoch;
    MobileRuntimeClient? asked;
    var askedAt = DateTime.now().toUtc();
    try {
      if (ref.read(pairedHostsControllerProvider).hasError) {
        // Unreadable storage says nothing about the pairing.
        setState(() => _authorizedClient = null);
        return;
      }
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
      asked = client;
      askedAt = DateTime.now().toUtc();
      final access = verifiedMobileManagementAccess(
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
      if (!identical(_authorizedClient, client)) _followRooms(client);
      capabilities = client.runtimeCapabilities;
      answered = true;
      _misses = 0;
      _changed = _outdated;
      setState(() {
        _access = mobileManagementAccessAt(access, capabilities);
        _authorizedClient = client;
        _unsupported = false;
        _error = null;
        _denied = access['enabled'] != true;
        if (_denied) widget.memory.clear();
      });
    } catch (error) {
      if (mounted && epoch == _epoch) {
        final client = asked;
        if (client != null &&
            mobileManagementOnlySlow(
              error,
              authorized:
                  identical(_authorizedClient, client) &&
                  identical(_usableClient(), client),
              changed: _changed,
              misses: _misses,
              askedAt: askedAt,
              lastReceivedAt: () => client.lastActivityAt,
            )) {
          _misses++;
          setState(() => _error = mobileManagementSlowMessage);
          return;
        }
        setState(() {
          // A refused check on an otherwise usable transport may be a revoked
          // device. Do not show its previous private cache. A check without
          // an answer is a slow network, which must not cost what was typed.
          if (_usableClient() != null && !mobileManagementUnanswered(error)) {
            _access = null;
            widget.memory.clear();
          }
          _authorizedClient = null;
          _error = mobileManagementUnanswered(error)
              ? mobileManagementSlowMessage
              : 'Management access could not be verified.';
        });
      }
    } finally {
      _checking = false;
      _schedule(
        _outdated
            ? Duration.zero
            : mobileManagementCheckInterval(capabilities, answered: answered),
      );
    }
  }

  bool _allowed(String method) => mobileManagementAllows(_access, method);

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
      throw ManagementUnanswered(
        'Management session is not authorized on this connection',
      );
    }
    final epoch = _epoch;
    final Object? result;
    try {
      result = await connection.request(type, payload, timeout);
    } catch (error, stack) {
      Error.throwWithStackTrace(mobileManagementFailure(error), stack);
    }
    if (!mounted ||
        epoch != _epoch ||
        !_foreground ||
        !identical(_authorizedClient, connection) ||
        !identical(_usableClient(), connection) ||
        !_allowed(type.substring(prefix.length))) {
      throw ManagementUnanswered(
        'Management request outcome requires verification',
      );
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
    _roomsInView.remove(this);
    _epoch++;
    _timer?.cancel();
    unawaited(_events?.cancel());
    unawaited(_roomChanges.close());
    unawaited(_sessionChanges.close());
    unawaited(_botChanges.close());
    unawaited(_agentChanges.close());
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    _roomsInView.show(this, widget.host.id, _seesRoom);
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
    return MobileWebLinks(
      child: ManagementSlowNote(
        slow: connected && _error == mobileManagementSlowMessage,
        child: widget.builder(context, (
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
          sessionChanges: _sessionChanges.stream,
          botChanges: _botChanges.stream,
          agentChanges: _agentChanges.stream,
          checking: _checking,
          refused: _unsupported || _denied,
          message: _unsupported
              ? widget.unsupportedMessage
              : _denied
              ? mobileManagementDisabledMessage
              : _error ?? 'Checking management access...',
          refresh: () => unawaited(_checkAccess()),
        )),
      ),
    );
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
