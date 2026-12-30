import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Compact model/thinking-level pill for a live Agent Terminal on Web.
/// Reuses the shared `TerminalModelChip` and `showTerminalModelSheet`.
class TerminalModelMenuControl extends ConsumerStatefulWidget {
  const TerminalModelMenuControl({
    super.key,
    required this.client,
    required this.runtimeId,
    required this.workspaceId,
    required this.tabId,
    required this.sessionId,
  });

  final MobileRuntimeClient client;
  final String runtimeId;
  final String workspaceId;
  final String tabId;
  final String sessionId;

  @override
  ConsumerState<TerminalModelMenuControl> createState() =>
      _TerminalModelMenuControlState();
}

class _TerminalModelMenuControlState
    extends ConsumerState<TerminalModelMenuControl> {
  final StreamController<void> _changes = StreamController<void>.broadcast();
  StreamSubscription<Object?>? _eventSub;
  TerminalModelMenuState? _state;
  bool _loading = false;
  bool _unavailable = false;
  int _generation = 0;

  @override
  void initState() {
    super.initState();
    _subscribe();
  }

  @override
  void didUpdateWidget(TerminalModelMenuControl oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.client, widget.client) ||
        oldWidget.workspaceId != widget.workspaceId ||
        oldWidget.tabId != widget.tabId ||
        oldWidget.sessionId != widget.sessionId) {
      _generation += 1;
      _state = null;
      _unavailable = false;
      _subscribe();
    }
  }

  @override
  void dispose() {
    unawaited(_eventSub?.cancel());
    unawaited(_changes.close());
    super.dispose();
  }

  void _subscribe() {
    unawaited(_eventSub?.cancel());
    _eventSub = widget.client.events.listen((event) {
      if (event.name != 'terminalModelChanged') return;
      if (event.payload['sessionId'] != widget.sessionId) return;
      if (!mounted) return;
      _changes.add(null);
      unawaited(_load());
    });
  }

  Map<String, Object?> get _owner => {
    'workspaceId': widget.workspaceId,
    'tabId': widget.tabId,
    'sessionId': widget.sessionId,
  };

  Future<TerminalModelMenuState> _load() async {
    final gen = ++_generation;
    if (mounted && _state == null) {
      setState(() => _loading = true);
    }
    try {
      final raw = await widget.client.requestMap(
        'mobile.terminalModel.get',
        _owner,
      );
      final parsed = TerminalModelMenuState.fromJson(raw);
      if (mounted && gen == _generation) {
        setState(() {
          _state = parsed;
          _loading = false;
          _unavailable = false;
        });
      }
      return parsed;
    } on Object {
      if (mounted && gen == _generation) {
        setState(() {
          _loading = false;
          if (_state == null) _unavailable = true;
        });
      }
      rethrow;
    }
  }

  void _openSheet() {
    unawaited(
      showTerminalModelSheet(
        context,
        load: _load,
        onSubmit: (model, effort) async {
          await widget.client.requestMap('mobile.terminalModel.switch', {
            ..._owner,
            if (model != null) 'model': model,
            if (effort != null) 'effort': effort,
          });
          await _load();
        },
        onCancel: () async {
          await widget.client.requestMap('mobile.terminalModel.cancel', _owner);
        },
        changes: _changes.stream,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final catalog = ref.watch(hostCatalogProvider(widget.runtimeId)).value;
    final isAgent =
        catalog?.agents.any(
          (item) =>
              item.workspaceId == widget.workspaceId &&
              item.tabId == widget.tabId &&
              item.terminalSessionId == widget.sessionId,
        ) ??
        false;
    if (!isAgent || _unavailable) return const SizedBox.shrink();
    if (_state == null && !_loading) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _state == null && !_loading && !_unavailable) {
          unawaited(
            _load().catchError(
              (Object _) => TerminalModelMenuState(
                workspaceId: widget.workspaceId,
                tabId: widget.tabId,
                sessionId: widget.sessionId,
                sessionInstanceId: 0,
                agentType: '',
                agentName: '',
              ),
            ),
          );
        }
      });
    }
    return TerminalModelChip(
      state: _state,
      loading: _loading,
      onTap: _openSheet,
    );
  }
}
