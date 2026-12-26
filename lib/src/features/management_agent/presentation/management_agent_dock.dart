import 'dart:math' as math;

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/presentation/management_composer_drop_target.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/features/management_agent/presentation/management_chat_platform.dart';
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
  bool _open = false;
  bool _expanded = false;

  void _toggleSize() => setState(() => _expanded = !_expanded);
  void _toggle() {
    setState(() => _open = !_open);
    if (_open) {
      _portal.show();
    } else {
      _portal.hide();
    }
  }

  void _showInWorkArea(String id) {
    if (_open) _toggle();
    if (ref.read(managementBotTabsProvider).contains(id)) {
      widget.onShowChat(id);
    } else {
      // The page of the group chat shows it already.
      widget.onShowRoom();
    }
  }

  @override
  Widget build(BuildContext context) {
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
          child: ManagementAgentPanel(
            key: ObjectKey(host),
            client: ManagementAgentClient(host.runtimeRequest),
            memory: memory,
            onClose: _toggle,
            expanded: _expanded,
            onToggleSize: _toggleSize,
            sessionsElsewhere: tabs.shown,
            onShowElsewhere: _showInWorkArea,
            composerBuilder: managementComposerDropTarget,
            platform: managementDesktopChatPlatform(
              ref,
              ManagementAgentClient(host.runtimeRequest),
              openRoom: () {
                ref
                    .read(managementBotTabsProvider.notifier)
                    .showRoom(memory.selectedRoom ?? '');
                memory.selectedRoom = null;
                if (_open) _toggle();
                widget.onShowRoom();
              },
            ),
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
          if (!_open && target != null) {
            if (tabs.shown.contains(target)) return _showInWorkArea(target);
            memory.selectedId = target;
          }
          _toggle();
        },
      ),
    );
  }
}
