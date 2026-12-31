import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/management/application/open_chats.dart';
import 'package:alera_web/src/features/management/application/room_status.dart';
import 'package:alera_web/src/features/quotas/presentation/quota_bar.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_control.dart';
import 'package:alera_web/src/features/workbench/presentation/host_menu.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_side_panel.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// A side of the workbench on a phone, which leaves a strip of the page to tap
/// for closing it.
class const PhoneDrawer({super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Drawer(
    width: math.min(
      AleraWebTokens.phoneDrawerWidth,
      MediaQuery.sizeOf(context).width - AleraWebTokens.phoneDrawerMargin,
    ),
    child: SafeArea(child: child),
  );
}

/// The top of the workbench on a phone: where the user is, and the two sides
/// that a wide window shows beside the page.
class const PhoneHeader({
  super.key,
  required final String title,
  required final String? subtitle,
  required final VoidCallback onProjects,

  /// Null where there are no files to show.
  required final ValueChanged<WorkbenchPanel>? onPanel,
  required final void Function(BuildContext button) onMore,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Container(
      height: AleraWebTokens.phoneHeaderHeight,
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space4),
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Row(
        children: [
          PhoneProjectsButton(onPressed: onProjects),
          Expanded(
            child: InkWell(
              onTap: onProjects,
              borderRadius: .circular(AleraTokens.radiusMd),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space8,
                ),
                child: Column(
                  mainAxisAlignment: .center,
                  crossAxisAlignment: .stretch,
                  children: [
                    Text(
                      title,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: text.titleSmall,
                    ),
                    if (subtitle case final subtitle? when subtitle.isNotEmpty)
                      Text(
                        subtitle,
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: text.labelSmall?.copyWith(
                          color: AleraTokens.foregroundMuted,
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ),
          if (onPanel case final onPanel?)
            for (final (panel, label) in _panels)
              _PanelButton(
                panel: panel,
                label: label,
                onPressed: () => onPanel(panel),
              ),
          PhoneMoreButton(onMore: onMore),
        ],
      ),
    );
  }
}

/// What a phone leads to by name. The others are beside them in the drawer.
const _panels = [
  (WorkbenchPanel.explorer, 'Files'),
  // Short, because it stands below an icon.
  (WorkbenchPanel.sourceControl, 'Git'),
];

class const _PanelButton({
  required final WorkbenchPanel panel,
  required final String label,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Tooltip(
    message: context.tr(panel.label),
    child: InkWell(
      onTap: onPressed,
      borderRadius: .circular(AleraTokens.radiusMd),
      child: ConstrainedBox(
        constraints: const BoxConstraints(
          minWidth: AleraWebTokens.phoneButtonSize,
          minHeight: AleraWebTokens.phoneButtonSize,
        ),
        child: Column(
          mainAxisAlignment: .center,
          spacing: AleraTokens.space2,
          children: [
            Icon(
              panelIcon(panel),
              size: AleraTokens.space16,
              color: AleraTokens.foregroundMuted,
            ),
            Tr(
              label,
              maxLines: 1,
              style: Theme.of(context).textTheme.labelSmall
                  ?.copyWith(color: AleraTokens.foregroundMuted),
            ),
          ],
        ),
      ),
    ),
  );
}

/// The same above a chat, whose own first row has no room for them.
class const PhonePanelStrip({
  super.key,
  required final ValueChanged<WorkbenchPanel> onPanel,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    height: AleraWebTokens.phonePanelStripHeight,
    decoration: const BoxDecoration(
      color: AleraTokens.surface,
      border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
    ),
    child: Row(
      crossAxisAlignment: .stretch,
      children: [
        for (final (panel, label) in _panels)
          Expanded(
            child: TextButton.icon(
              style: TextButton.styleFrom(
                foregroundColor: AleraTokens.foregroundMuted,
                shape: const RoundedRectangleBorder(),
              ),
              onPressed: () => onPanel(panel),
              icon: Icon(panelIcon(panel), size: AleraTokens.space16),
              label: Tr(label),
            ),
          ),
      ],
    ),
  );
}

class const PhoneButton({
  super.key,
  required final String tooltip,
  required final IconData icon,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => IconAction(
    tooltip: tooltip,
    icon: icon,
    size: AleraWebTokens.phoneButtonSize,
    iconSize: AleraTokens.space20,
    onPressed: onPressed,
  );
}

class const PhoneProjectsButton({
  super.key,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => PhoneButton(
    tooltip: 'Projects',
    icon: LucideIcons.panelLeft,
    onPressed: onPressed,
  );
}

class const PhoneMoreButton({
  super.key,
  required final void Function(BuildContext button) onMore,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => PhoneButton(
    tooltip: 'More Actions',
    icon: LucideIcons.ellipsisVertical,
    onPressed: () => onMore(context),
  );
}

/// The pages of the workbench along the bottom, where a thumb reaches them, in
/// the order of the phone app. A wide window lists its own in its rail.
class const PhoneNavigation({super.key, required final String runtimeId})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final view = ref.watch(currentWorkbenchViewProvider);
    final attention = ref.watch(agentAttentionCountProvider(runtimeId));
    void show(WorkbenchView target) =>
        ref.read(currentWorkbenchViewProvider.notifier).show(target);
    return Container(
      height: AleraWebTokens.phoneNavigationHeight,
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(top: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Row(
        crossAxisAlignment: .stretch,
        children: [
          _Destination(
            label: context.tr('Chats'),
            icon: LucideIcons.messagesSquare,
            selected: view == .chats,
            count: ref.watch(roomBadgeProvider(runtimeId)),
            // Back to the chat that was open last, or to the group chat.
            onTap: ref.read(openChatsProvider(runtimeId).notifier).showChat,
          ),
          _Destination(
            label: context.tr('Workspace'),
            icon: LucideIcons.squareTerminal,
            selected: view == .workspace,
            onTap: () => show(.workspace),
          ),
          _Destination(
            label: context.tr('Agents'),
            icon: LucideIcons.bell,
            selected: view == .agents,
            count: attention,
            onTap: () => show(.agents),
          ),
          _Destination(
            label: context.tr('Quotas'),
            icon: LucideIcons.gauge,
            selected: view == .quotas,
            onTap: () => show(.quotas),
          ),
        ],
      ),
    );
  }
}

class const _Destination({
  required final String label,
  required final IconData icon,
  required final bool selected,
  required final VoidCallback onTap,
  final int count = 0,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final color = selected
        ? AleraTokens.foreground
        : AleraTokens.foregroundMuted;
    return Expanded(
      child: Semantics(
        button: true,
        selected: selected,
        child: InkWell(
          onTap: onTap,
          child: Column(
            mainAxisAlignment: .center,
            spacing: AleraTokens.space4,
            children: [
              Badge.count(
                count: count,
                isLabelVisible: count > 0,
                backgroundColor: AleraTokens.warning,
                textColor: AleraTokens.bg,
                child: Icon(icon, size: AleraTokens.space20, color: color),
              ),
              Text(
                label,
                maxLines: 1,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.labelSmall?.copyWith(
                  color: color,
                  fontWeight: selected ? .w600 : .w500,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// What the status bar of a wide window tells, below the projects.
class const PhoneStatus({
  super.key,
  required final CloudRuntimeProfile host,
  required final ValueChanged<CloudRuntimeProfile> onHostSelected,
  required final VoidCallback onManageHosts,
  required final WorkspaceSummary? workspace,
  required final ValueChanged<String> onOpenWorkspace,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final runtimeId = host.id;
    return Container(
      height: AleraWebTokens.phoneButtonSize,
      decoration: const BoxDecoration(
        color: AleraTokens.surface,
        border: Border(top: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: LayoutBuilder(
        builder: (context, box) {
          final slot = (box.maxWidth * 0.4).clamp(96.0, 140.0);
          return Row(
            children: [
              HostMenu(
                host: host,
                onSelected: onHostSelected,
                onManage: onManageHosts,
                maxWidth: slot,
              ),
              const VerticalDivider(width: 1, color: AleraTokens.borderSubtle),
              Expanded(child: QuotaBar(runtimeId: runtimeId)),
              if (workspace case final workspace?)
                ConstrainedBox(
                  constraints: BoxConstraints(maxWidth: slot),
                  child: BranchControl(
                    key: ValueKey((runtimeId, workspace.id)),
                    runtimeId: runtimeId,
                    workspace: workspace,
                    onOpenWorkspace: onOpenWorkspace,
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}
