import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_localizations.dart';

/// The row that names the open conversation and opens the session list.
class ManagementSessionSelector extends StatelessWidget {
  const ManagementSessionSelector({
    super.key,
    required this.title,
    required this.status,
    required this.inRoom,
    required this.touch,
    required this.sheet,
    required this.leading,
    required this.openPlace,
    required this.trailing,
    required this.showSessions,
    required this.waitingCount,
    required this.iconStyle,
    required this.textStyle,
    required this.onToggleSessions,
    required this.openInTab,
    required this.pendingCreate,
    required this.onCreate,
    required this.showRefresh,
    required this.refreshButton,
    required this.sessionMenu,
    required this.panelButtons,
  });

  final String title;
  final Widget? status;
  final bool inRoom;
  final bool touch;
  final bool sheet;
  final Widget? leading;
  final Widget? openPlace;
  final Widget? trailing;
  final bool showSessions;
  final int waitingCount;
  final ButtonStyle iconStyle;
  final ButtonStyle textStyle;
  final VoidCallback onToggleSessions;
  final VoidCallback? openInTab;
  final bool pendingCreate;
  final VoidCallback? onCreate;
  final bool showRefresh;
  final Widget Function() refreshButton;
  final Widget Function() sessionMenu;
  final List<Widget> Function() panelButtons;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: touch ? 8 : 4,
        vertical: sheet
            ? 0
            : touch
            ? 4
            : 1,
      ),
      child: IconButtonTheme(
        data: IconButtonThemeData(
          style: sheet
              ? IconButton.styleFrom(visualDensity: VisualDensity.compact)
              : touch
              ? null
              : iconStyle,
        ),
        child: Row(
          children: [
            if (sheet) ?leading,
            Expanded(
              child: TextButton.icon(
                key: const Key('management-session-selector'),
                style: !touch
                    ? textStyle
                    : sheet && openPlace != null
                    // Two lines in the height of one.
                    ? TextButton.styleFrom(
                        padding: const EdgeInsets.fromLTRB(12, 4, 16, 4),
                      )
                    : null,
                onPressed: onToggleSessions,
                icon: showSessions
                    ? const Icon(Icons.arrow_back, size: 18)
                    : _WaitingBadge(
                        key: const Key('management-sessions-waiting'),
                        count: waitingCount,
                        child: const Icon(Icons.history, size: 18),
                      ),
                label: Align(
                  alignment: Alignment.centerLeft,
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        showSessions
                            ? managementText(context, 'Back to conversation')
                            : title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                      if (sheet) ?openPlace,
                    ],
                  ),
                ),
              ),
            ),
            if (status case final status?) status,
            if (openInTab case final open?)
              IconButton(
                key: const Key('management-room-open-tab'),
                tooltip: managementText(context, 'Open in a Tab'),
                onPressed: open,
                icon: const Icon(Icons.open_in_new, size: 18),
              ),
            IconButton(
              tooltip: managementText(
                context,
                pendingCreate
                    ? 'Retry creating session'
                    : 'New session (default Agent)',
              ),
              onPressed: onCreate,
              icon: const Icon(Icons.add, size: 18),
            ),
            if (showRefresh) refreshButton() else if (!inRoom) sessionMenu(),
            if (sheet) ...[...panelButtons(), ?trailing],
          ],
        ),
      ),
    );
  }
}

/// Session actions. Labels are resolved before the menu route is built,
/// because that route sits outside the mobile locale scope.
class ManagementSessionMenu extends StatelessWidget {
  const ManagementSessionMenu({
    super.key,
    required this.record,
    required this.busy,
    required this.touch,
    required this.listed,
    required this.canControl,
    required this.pendingCreate,
    required this.fresh,
    required this.active,
    required this.canRead,
    required this.sessionId,
    required this.hasReceiptArchive,
    required this.single,
    required this.canRemove,
    required this.includeArchived,
    required this.onNewWithOptions,
    required this.onFind,
    required this.onRemove,
    required this.onOperationHistory,
    required this.onToggleArchived,
    required this.onDiscardCreate,
    required this.onEdit,
  });

  final ManagementJson? record;
  final bool busy;
  final bool touch;

  /// Read when the menu opens, so a change since the button was built is seen.
  final bool Function() listed;
  final bool Function() canControl;
  final bool Function() pendingCreate;
  final bool Function() fresh;
  final bool Function() active;
  final bool Function() canRead;
  final String? Function() sessionId;
  final bool Function() hasReceiptArchive;
  final bool Function() single;
  final bool Function() canRemove;
  final bool Function() includeArchived;
  final VoidCallback onNewWithOptions;
  final VoidCallback onFind;
  final VoidCallback onRemove;
  final VoidCallback onOperationHistory;
  final VoidCallback onToggleArchived;
  final VoidCallback onDiscardCreate;
  final ValueChanged<String> onEdit;

  bool _currentArchive() {
    final id = sessionId();
    return record != null &&
        fresh() &&
        canRead() &&
        record!['id'] == id &&
        hasReceiptArchive();
  }

  @override
  Widget build(BuildContext context) {
    // Popup routes live outside the mobile ManagementLocaleScope.
    // Resolve UI labels before the menu is mounted in the Navigator overlay.
    final locale = managementLocale(context);
    String label(String source) => managementTranslate(locale, source);
    return PopupMenuButton<String>(
      tooltip: managementText(context, 'Session options'),
      enabled: !busy,
      padding: touch ? const EdgeInsets.all(8) : EdgeInsets.zero,
      icon: const Icon(Icons.more_vert, size: 18),
      itemBuilder: (context) => [
        if (listed() && canControl() && !pendingCreate())
          PopupMenuItem(
            value: 'newWithOptions',
            child: Text(label('New session with options')),
          ),
        if (record != null && canControl() && fresh()) ...[
          PopupMenuItem(value: 'rename', child: Text(label('Rename'))),
          if (listed())
            PopupMenuItem(
              value: 'pin',
              child: Text(label(record!['pinned'] == true ? 'Unpin' : 'Pin')),
            ),
          if (listed())
            PopupMenuItem(
              value: 'archive',
              enabled: fresh() && !active(),
              child: Text(
                label(
                  record!['archived'] == true
                      ? 'Restore archived session'
                      : 'Archive',
                ),
              ),
            ),
        ],
        if (_currentArchive())
          PopupMenuItem(value: 'find', child: Text(label('Find in Chat'))),
        if (_currentArchive())
          PopupMenuItem(
            value: 'operationHistory',
            child: Text(label('Operation history')),
          ),
        if (single() && canRemove())
          PopupMenuItem(value: 'remove', child: Text(label('Remove Chat'))),
        if (listed())
          CheckedPopupMenuItem(
            value: 'showArchived',
            checked: includeArchived(),
            child: Text(label('Show archived')),
          ),
        if (listed() && pendingCreate())
          PopupMenuItem(
            value: 'discardCreate',
            child: Text(label('Discard pending creation')),
          ),
      ],
      onSelected: (operation) {
        if (operation == 'newWithOptions') {
          onNewWithOptions();
        } else if (operation == 'find') {
          onFind();
        } else if (operation == 'remove') {
          onRemove();
        } else if (operation == 'operationHistory') {
          if (_currentArchive() && sessionId() != null) onOperationHistory();
        } else if (operation == 'showArchived') {
          onToggleArchived();
        } else if (operation == 'discardCreate') {
          onDiscardCreate();
        } else if (record != null && canControl() && fresh()) {
          onEdit(operation);
        }
      },
    );
  }
}

/// How much waits for the user in all conversations, beside their icon.
class _WaitingBadge extends StatelessWidget {
  const _WaitingBadge({super.key, required this.count, required this.child});

  final int count;
  final Widget child;

  @override
  Widget build(BuildContext context) => count == 0
      ? child
      : Semantics(
          label: managementText(context, '{count} waiting in conversations', {
            'count': count,
          }),
          child: ExcludeSemantics(
            child: Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 2,
              children: [
                child,
                Badge(
                  backgroundColor: ManagementColors.waiting,
                  textColor: ManagementColors.onWaiting,
                  label: Text(count > 99 ? '99+' : '$count'),
                ),
              ],
            ),
          ),
        );
}
