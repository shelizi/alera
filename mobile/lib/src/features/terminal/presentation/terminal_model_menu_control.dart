import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/agent_presence_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Room for the model pill above the first line of an Agent Terminal.
const double terminalModelInset = AleraTokens.space32;

/// Whether an Agent works in this Terminal, so that the model pill is shown.
bool watchAgentTerminal(
  WidgetRef ref, {
  required String hostId,
  required String workspaceId,
  required String tabId,
  required String sessionId,
}) => ref.watch(
  agentPresenceControllerProvider(hostId).select(
    (presence) =>
        presence.value?.any(
          (item) =>
              item.workspaceId == workspaceId &&
              item.tabId == tabId &&
              item.terminalSessionId == sessionId,
        ) ??
        false,
  ),
);

/// Compact model/thinking-level pill for a live Agent Terminal on Mobile.
/// Renders nothing when no Agent is detected on the tab or the Host lacks the
/// mobile runtime client surface.
class TerminalModelMenuControl extends ConsumerStatefulWidget {
  const TerminalModelMenuControl({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.tabId,
    required this.sessionId,
    this.onAvailable,
  });

  final String hostId;
  final String workspaceId;
  final String tabId;
  final String sessionId;

  /// Told after each answer whether the pill of this session is shown. An
  /// older Host has no model menu, and then no room is kept for it.
  final void Function(String sessionId, {required bool available})? onAvailable;

  @override
  ConsumerState<TerminalModelMenuControl> createState() =>
      _TerminalModelMenuControlState();
}

class _TerminalModelMenuControlState
    extends ConsumerState<TerminalModelMenuControl> {
  final StreamController<void> _changes = StreamController<void>.broadcast();
  StreamSubscription<Object?>? _eventSub;
  MobileRuntimeClient? _subscribedClient;
  TerminalModelMenuState? _state;
  bool _loading = false;
  bool _unavailable = false;
  int _generation = 0;

  @override
  void didUpdateWidget(TerminalModelMenuControl oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.hostId != widget.hostId ||
        oldWidget.workspaceId != widget.workspaceId ||
        oldWidget.tabId != widget.tabId ||
        oldWidget.sessionId != widget.sessionId) {
      _generation += 1;
      _state = null;
      _unavailable = false;
      _detachEvents();
    }
  }

  @override
  void dispose() {
    _detachEvents();
    unawaited(_changes.close());
    super.dispose();
  }

  void _detachEvents() {
    unawaited(_eventSub?.cancel());
    _eventSub = null;
    _subscribedClient = null;
  }

  void _attachEvents(MobileRuntimeClient client) {
    if (identical(_subscribedClient, client)) return;
    _detachEvents();
    _subscribedClient = client;
    _eventSub = client.events.listen((event) {
      if (event.name != 'terminalModelChanged') return;
      if (event.payload['sessionId'] != widget.sessionId) return;
      if (!mounted) return;
      _changes.add(null);
      unawaited(_load(client));
    });
  }

  Map<String, Object?> get _owner => {
    'workspaceId': widget.workspaceId,
    'tabId': widget.tabId,
    'sessionId': widget.sessionId,
  };

  Future<TerminalModelMenuState> _load(MobileRuntimeClient client) async {
    final gen = ++_generation;
    if (mounted && _state == null) {
      setState(() => _loading = true);
    }
    try {
      final raw = await client.requestMap('mobile.terminalModel.get', _owner);
      final parsed = TerminalModelMenuState.fromJson(raw);
      if (mounted && gen == _generation) {
        setState(() {
          _state = parsed;
          _loading = false;
          _unavailable = false;
        });
        widget.onAvailable?.call(widget.sessionId, available: true);
      }
      return parsed;
    } on Object {
      if (mounted && gen == _generation) {
        setState(() {
          _loading = false;
          if (_state == null) _unavailable = true;
        });
        widget.onAvailable?.call(widget.sessionId, available: !_unavailable);
      }
      rethrow;
    }
  }

  void _openSheet(MobileRuntimeClient client) {
    unawaited(
      showTerminalModelSheet(
        context,
        load: () => _load(client),
        onSubmit: (model, effort) async {
          await client.requestMap('mobile.terminalModel.switch', {
            ..._owner,
            'model': ?model,
            'effort': ?effort,
          });
          await _load(client);
        },
        onCancel: () async {
          await client.requestMap('mobile.terminalModel.cancel', _owner);
        },
        changes: _changes.stream,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final isAgent = watchAgentTerminal(
      ref,
      hostId: widget.hostId,
      workspaceId: widget.workspaceId,
      tabId: widget.tabId,
      sessionId: widget.sessionId,
    );
    if (!isAgent || _unavailable) return const SizedBox.shrink();
    final client = ref.watch(workspaceClientProvider(widget.hostId)).value;
    if (client is! MobileRuntimeClient) return const SizedBox.shrink();
    _attachEvents(client);
    if (_state == null && !_loading) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _state == null && !_loading && !_unavailable) {
          unawaited(_load(client).catchError((Object _) => _emptyState()));
        }
      });
    }
    return TerminalModelChip(
      state: _state,
      loading: _loading,
      onTap: () => _openSheet(client),
    );
  }

  TerminalModelMenuState _emptyState() => TerminalModelMenuState(
    workspaceId: widget.workspaceId,
    tabId: widget.tabId,
    sessionId: widget.sessionId,
    sessionInstanceId: 0,
    agentType: '',
    agentName: '',
  );
}
