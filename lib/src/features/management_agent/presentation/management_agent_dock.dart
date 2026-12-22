import 'dart:math' as math;

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_navigation.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera_management_ui/alera_management_ui.dart';

export 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementAgentPanel;

/// A global dock. Hiding it destroys the view and polling timer, not the
/// Host process. Cached conversation, selection and draft survive collapse.
class ManagementAgentDock extends ConsumerStatefulWidget {
  const ManagementAgentDock({super.key, this.botNavigation});
  final ManagementBotNavigation? botNavigation;
  @override
  ConsumerState<ManagementAgentDock> createState() =>
      _ManagementAgentDockState();
}

class _ManagementAgentDockState extends ConsumerState<ManagementAgentDock> {
  final _portal = OverlayPortalController();
  ManagementSessionMemory _memory = ManagementSessionMemory();
  Object? _hostIdentity;
  bool _open = false;
  bool _expanded = false;
  ManagementBotOpenRequest? _botTarget;
  @override
  void initState() {
    super.initState();
    widget.botNavigation?.addListener(_openBotTarget);
  }

  @override
  void didUpdateWidget(covariant ManagementAgentDock oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.botNavigation != widget.botNavigation) {
      oldWidget.botNavigation?.removeListener(_openBotTarget);
      widget.botNavigation?.addListener(_openBotTarget);
    }
  }

  @override
  void dispose() {
    widget.botNavigation?.removeListener(_openBotTarget);
    super.dispose();
  }

  void _openBotTarget() {
    final target = widget.botNavigation?.value;
    if (target == null ||
        !identical(_hostIdentity, target.host) ||
        !identical(ref.read(runtimeHostClientProvider), target.host)) {
      return;
    }
    if (!_open) _memory.selectedId = target.sessionId;
    setState(() {
      _botTarget = target;
      _open = true;
    });
    _portal.show();
  }

  void _toggleSize() => setState(() => _expanded = !_expanded);
  void _toggle() {
    setState(() => _open = !_open);
    if (_open) {
      _portal.show();
    } else {
      _portal.hide();
    }
  }

  @override
  Widget build(BuildContext context) {
    final host = ref.watch(runtimeHostClientProvider);
    if (!identical(_hostIdentity, host)) {
      // A changed connection must not inherit another Host's drafts or
      // cached approval state. The previous panel owns its old memory.
      _hostIdentity = host;
      _memory = ManagementSessionMemory();
      _botTarget = null;
    }
    return OverlayPortal(
      controller: _portal,
      overlayChildBuilder: (context) {
        final size = MediaQuery.sizeOf(context);
        return Positioned(
          right: 8,
          bottom: 34,
          width: math.max(
            1.0,
            math.min(_expanded ? 900.0 : 400.0, size.width - 16),
          ),
          height: math.max(
            1.0,
            math.min(_expanded ? 760.0 : 520.0, size.height - 50),
          ),
          child: ManagementAgentPanel(
            key: ObjectKey(host),
            client: ManagementAgentClient(host.runtimeRequest),
            memory: _memory,
            onClose: _toggle,
            expanded: _expanded,
            onToggleSize: _toggleSize,
            navigationTarget: _botTarget == null
                ? null
                : (request: _botTarget!, id: _botTarget!.sessionId),
          ),
        );
      },
      child: ManagementAttentionButton(
        key: const Key('management-agent-dock'),
        connectionIdentity: host,
        compact: true,
        open: _open,
        load: ManagementAgentClient(host.runtimeRequest).attention,
        onTap: (target) {
          if (!_open && target != null) _memory.selectedId = target;
          _toggle();
        },
      ),
    );
  }
}
