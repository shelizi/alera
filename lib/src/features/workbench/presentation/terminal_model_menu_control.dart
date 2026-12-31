import 'dart:async';

import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/agent_status/application/agent_status_controller.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Keeps the first lines of an Agent Terminal below its model pill.
class const TerminalModelInset({
  super.key,
  required final String? sessionId,
  final bool available = true,
  required final Widget child,
}) extends ConsumerWidget {
  static const double height = AleraTokens.space32;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final session = sessionId;
    final shown =
        available &&
        session != null &&
        ref.watch(
          agentStatusByTerminalSessionProvider(
            session,
          ).select((status) => status != null),
        );
    return Padding(
      padding: EdgeInsets.only(top: shown ? height : 0),
      child: child,
    );
  }
}

/// Compact model/thinking-level pill for a live Agent Terminal in Classic.
/// Reuses the shared `TerminalModelChip` and `showTerminalModelSheet`.
class TerminalModelMenuControl extends ConsumerStatefulWidget {
  const TerminalModelMenuControl({
    super.key,
    required this.workspaceId,
    required this.tabId,
    required this.sessionId,
    this.onAvailable,
  });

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
    if (oldWidget.workspaceId != widget.workspaceId ||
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
    final host = ref.read(runtimeHostClientProvider);
    _eventSub = host.runtimeEvents.listen((event) {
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
    final host = ref.read(runtimeHostClientProvider);
    final gen = ++_generation;
    if (mounted && _state == null) {
      setState(() => _loading = true);
    }
    try {
      final raw = await host.runtimeRequest('terminalModel.get', _owner);
      if (raw is! Map) {
        throw StateError('Invalid terminal model response.');
      }
      final parsed = TerminalModelMenuState.fromJson(
        Map<String, Object?>.from(raw),
      );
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

  void _openSheet() {
    final host = ref.read(runtimeHostClientProvider);
    unawaited(
      showTerminalModelSheet(
        context,
        load: _load,
        onSubmit: (model, effort) async {
          await host.runtimeRequest('terminalModel.switch', {
            ..._owner,
            'model': ?model,
            'effort': ?effort,
          });
          await _load();
        },
        onCancel: () async {
          await host.runtimeRequest('terminalModel.cancel', _owner);
        },
        changes: _changes.stream,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final status = ref.watch(
      agentStatusByTerminalSessionProvider(widget.sessionId),
    );
    if (status == null || _unavailable) return const SizedBox.shrink();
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
