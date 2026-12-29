import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/application/room_status.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The group chat, pinned before the tabs of the workspace, and the files that
/// were opened from it. It belongs to no project, so it is always there and
/// always at the same place. Chats of single Bots open in the same tab.
class const ChatTab({super.key, required final String runtimeId})
    extends ConsumerWidget {
  /// What the files may take from the tabs of the workspace.
  static const _maxFilesWidth = 320.0;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tabs = ref.watch(openChatsProvider(runtimeId));
    final chats = ref.read(openChatsProvider(runtimeId).notifier);
    final shown = ref.watch(currentWorkbenchViewProvider) == .chats;
    final count = ref.watch(roomBadgeProvider(runtimeId));
    return Row(
      mainAxisSize: .min,
      children: [
        Badge.count(
          count: count,
          isLabelVisible: count > 0,
          backgroundColor: AleraTokens.warning,
          textColor: AleraTokens.bg,
          child: IconAction(
            key: const Key('chat-tab'),
            tooltip: 'Group Chat',
            icon: LucideIcons.messagesSquare,
            selected: shown && tabs.fileId == null,
            onPressed: chats.showChat,
          ),
        ),
        const SizedBox(width: AleraTokens.space8),
        if (tabs.files.isNotEmpty)
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: _maxFilesWidth),
            child: SingleChildScrollView(
              scrollDirection: .horizontal,
              child: Row(
                children: [
                  for (final file in tabs.files)
                    _FileTab(
                      key: ValueKey('chat-file-${file.id}'),
                      file: file,
                      selected: shown && tabs.fileId == file.id,
                      onTap: () => chats.showFile(file.id),
                      onClose: () => chats.closeFile(file.id),
                    ),
                ],
              ),
            ),
          ),
      ],
    );
  }
}

class const _FileTab({
  super.key,
  required final ManagementOpenFile file,
  required final bool selected,
  required final VoidCallback onTap,
  required final VoidCallback onClose,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final color = selected
        ? AleraTokens.foreground
        : AleraTokens.foregroundMuted;
    final shape = BorderRadius.circular(AleraTokens.radiusSm);
    return Padding(
      padding: const EdgeInsets.only(right: AleraTokens.space4),
      child: Listener(
        // Like the tabs of a workspace, a middle click closes.
        onPointerDown: (event) {
          if (event.buttons == kMiddleMouseButton) onClose();
        },
        child: Material(
          color: selected ? AleraTokens.surfaceElevated : Colors.transparent,
          borderRadius: shape,
          child: InkWell(
            onTap: onTap,
            borderRadius: shape,
            child: Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space8,
                vertical: AleraTokens.space4,
              ),
              child: Row(
                spacing: AleraTokens.space6,
                children: [
                  file.icon == null
                      ? FileIcon(path: file.name, size: AleraTokens.iconSm)
                      : Icon(file.icon, size: AleraTokens.iconSm, color: color),
                  ConstrainedBox(
                    constraints: const BoxConstraints(
                      maxWidth: AleraTokens.tabTitleMaxWidthEditor,
                    ),
                    child: Tooltip(
                      message: [file.name, ?file.place].join('\n'),
                      child: Text(
                        file.name,
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: Theme.of(context).textTheme.bodySmall
                            ?.copyWith(color: color),
                      ),
                    ),
                  ),
                  IconAction(
                    tooltip: 'Close Tab',
                    icon: LucideIcons.x,
                    size: AleraTokens.space20,
                    iconSize: AleraTokens.iconSm,
                    onPressed: onClose,
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
