import 'dart:async';
import 'dart:math' as math;

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_dock_visibility.dart';
import 'package:alera/src/features/management_agent/presentation/management_composer_drop_target.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/features/management_agent/presentation/management_desktop_panel.dart';
import 'package:alera/src/features/management_agent/presentation/management_floating_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:alera_management_ui/alera_management_ui.dart';

export 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementAgentPanel;

/// A global dock for quick questions. Hiding it destroys the view and polling
/// timer, not the Host process. Cached conversation, selection and draft
/// survive collapse. A chat open in the main work area is shown there instead.
class ManagementAgentDock extends ConsumerStatefulWidget {
  const ManagementAgentDock({
    super.key,
    required this.onShowChat,
    required this.onShowRoom,
  });
  final ValueChanged<String> onShowChat;
  final VoidCallback onShowRoom;
  @override
  ConsumerState<ManagementAgentDock> createState() =>
      _ManagementAgentDockState();
}

class _ManagementAgentDockState extends ConsumerState<ManagementAgentDock> {
  final _portal = OverlayPortalController();
  bool _expanded = false;

  void _toggleSize() => setState(() => _expanded = !_expanded);

  /// Where the keyboard was before a shortcut opened the window.
  FocusNode? _before;

  bool get _open => ref.read(managementDockVisibilityProvider).open;
  void _toggle() =>
      ref.read(managementDockVisibilityProvider.notifier).toggle();

  @override
  void initState() {
    super.initState();
    ref.listenManual(managementDockVisibilityProvider, (previous, next) {
      if (next.open == (previous?.open ?? false)) return;
      if (next.open) {
        _before = next.typing ? FocusManager.instance.primaryFocus : null;
        _portal.show();
      } else {
        _portal.hide();
        final before = _before;
        _before = null;
        if (before?.context?.mounted ?? false) before!.requestFocus();
      }
    });
    // It outlives this widget.
    if (_open) _portal.show();
  }

  void _hide() {
    if (_open) _toggle();
  }

  void _showInWorkArea(String id) {
    _hide();
    if (ref.read(managementBotTabsProvider).contains(id)) {
      widget.onShowChat(id);
    } else {
      // The page of the group chat shows it already.
      widget.onShowRoom();
    }
  }

  @override
  Widget build(BuildContext context) {
    final dock = ref.watch(managementDockVisibilityProvider);
    final floating = ref.watch(managementFloatingPanelProvider);
    final host = ref.watch(runtimeHostClientProvider);
    final tabs = ref.watch(managementBotTabsProvider);
    final memory = ref.read(managementBotTabsProvider.notifier).memory;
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
          child: ManagementDesktopPanel(
            onClose: _toggle,
            onContinueInWorkArea: _hide,
            onShowChat: widget.onShowChat,
            onShowRoom: widget.onShowRoom,
            composerBuilder: managementComposerDropTarget,
            takesKeyboard: dock.typing,
            expanded: _expanded,
            onToggleSize: _toggleSize,
            window: floating.available
                ? ManagementPanelWindow(
                    floating: false,
                    onMove: () => unawaited(floating.popOut()),
                  )
                : null,
          ),
        );
      },
      child: ListenableBuilder(
        listenable: floating,
        builder: (context, _) => ManagementAttentionButton(
          key: const Key('management-agent-dock'),
          connectionIdentity: host,
          compact: true,
          open: dock.open || floating.isOpen,
          load: ManagementAgentClient(host.runtimeRequest).attention,
          onTap: (target) {
            if (!_open && target != null) {
              if (tabs.shown.contains(target)) return _showInWorkArea(target);
              memory
                ..selectedId = target
                ..selectedRoom = null;
              ref.read(managementBotTabsProvider.notifier).chooseInDock(target);
            }
            if (floating.available) {
              unawaited(floating.press(sessionId: target));
            } else {
              _toggle();
            }
          },
        ),
      ),
    );
  }
}
