import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

const mobileManagementCapability = 'mobileManagementAgentV1';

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

Future<void> showMobileManagementAgent(
  BuildContext context,
  PairedHostProfile host,
  ManagementSessionMemory memory,
) => showModalBottomSheet<void>(
  context: context,
  isScrollControlled: true,
  useSafeArea: true,
  showDragHandle: true,
  builder: (_) => ManagementSystemLocale(
    child: MobileManagementAgentSheet(host: host, memory: memory),
  ),
);

class MobileManagementAgentSheet extends ConsumerStatefulWidget {
  const MobileManagementAgentSheet({
    super.key,
    required this.host,
    required this.memory,
  });
  final PairedHostProfile host;
  final ManagementSessionMemory memory;
  @override
  ConsumerState<MobileManagementAgentSheet> createState() =>
      _MobileManagementAgentSheetState();
}

class _MobileManagementAgentSheetState
    extends ConsumerState<MobileManagementAgentSheet>
    with WidgetsBindingObserver {
  ManagementJson? _access;
  MobileRuntimeClient? _authorizedClient;
  Timer? _timer;
  bool _checking = false;
  bool _expanded = false;
  bool _foreground = true;
  bool _unsupported = false;
  bool _denied = false;
  String? _error;
  int _epoch = 0;
  final _disconnectedIdentity = Object();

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
      if (!client.runtimeCapabilities.contains(mobileManagementCapability)) {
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
    if (const {
      'sessions',
      'sessionStatus',
      'sessionHistory',
      'actionReceipts',
      'events',
    }.contains(method)) {
      return true;
    }
    if (const {'permission', 'actionDecision'}.contains(method)) {
      return access['canReview'] == true;
    }
    return access['canControl'] == true &&
        const {
          'createSession',
          'updateSession',
          'startSession',
          'prompt',
          'cancel',
          'stop',
          'flushHistory',
        }.contains(method);
  }

  ManagementAgentClient _clientFor(MobileRuntimeClient? connection) =>
      ManagementAgentClient.mobile((type, payload, timeout) async {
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
      });

  @override
  void dispose() {
    _epoch++;
    _timer?.cancel();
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
    final bottom = MediaQuery.viewInsetsOf(context).bottom;
    return Padding(
      padding: EdgeInsets.only(bottom: bottom),
      child: FractionallySizedBox(
        heightFactor: _expanded ? 1 : .72,
        alignment: Alignment.bottomCenter,
        child: access != null && access['enabled'] == true
            ? ManagementAgentPanel(
                key: ObjectKey(
                  connected ? _authorizedClient : _disconnectedIdentity,
                ),
                client: _clientFor(connected ? _authorizedClient : null),
                memory: widget.memory,
                mobileAccess: access,
                connected: connected,
                active: _foreground,
                expanded: _expanded,
                onClose: () => Navigator.of(context).pop(),
                onToggleSize: () => setState(() => _expanded = !_expanded),
              )
            : Column(
                children: [
                  ListTile(
                    leading: const Icon(Icons.smart_toy_outlined),
                    title: const ManagementText('Management Agent'),
                    subtitle: Text(widget.host.effectiveName),
                    trailing: IconButton(
                      tooltip: managementText(context, 'Close'),
                      icon: const Icon(Icons.close),
                      onPressed: () => Navigator.of(context).pop(),
                    ),
                  ),
                  Expanded(
                    child: Center(
                      child: Padding(
                        padding: const EdgeInsets.all(24),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            if (_checking)
                              const CircularProgressIndicator()
                            else
                              const Icon(Icons.lock_outline, size: 36),
                            const SizedBox(height: 12),
                            ManagementText(
                              _unsupported
                                  ? 'Update the desktop Host to use Management Agent.'
                                  : _denied
                                  ? 'Enable paired mobile management access in the desktop Management Agent settings.'
                                  : _error ?? 'Checking management access...',
                              textAlign: TextAlign.center,
                            ),
                            const SizedBox(height: 12),
                            OutlinedButton(
                              onPressed: _checking
                                  ? null
                                  : () => unawaited(_checkAccess()),
                              child: const ManagementText('Refresh'),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
                ],
              ),
      ),
    );
  }
}
