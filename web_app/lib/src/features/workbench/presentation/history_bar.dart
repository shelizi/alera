import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The band above a list of commits.
class const HistoryBar({
  super.key,
  required final String title,
  required final int? count,

  /// Whether there are commits beyond [count].
  required final bool more,
  required final bool busy,
  required final VoidCallback onRefresh,

  /// Which commits are shown. Beside the title.
  final Widget? view,
  final List<Widget> actions = const [],
}) extends StatelessWidget {
  // What the title keeps before the actions have to scroll.
  static const _actionsShare = 0.62;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return LayoutBuilder(
      builder: (context, box) => Container(
        height: AleraWebTokens.headerHeight,
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
        decoration: const BoxDecoration(
          border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
        ),
        child: Row(
          spacing: AleraTokens.space8,
          children: [
            const Icon(
              LucideIcons.gitGraph,
              size: AleraTokens.space16,
              color: AleraTokens.foregroundMuted,
            ),
            Expanded(
              child: Row(
                spacing: AleraTokens.space8,
                children: [
                  Flexible(
                    child: Text(
                      title,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: text.titleSmall,
                    ),
                  ),
                  if (count case final count?)
                    Text(
                      '$count${more ? '+' : ''}',
                      style: text.labelSmall?.copyWith(
                        color: AleraTokens.foregroundFaint,
                      ),
                    ),
                  if (view case final view?) Flexible(flex: 3, child: view),
                ],
              ),
            ),
            if (busy)
              const SizedBox.square(
                dimension: AleraTokens.iconSm,
                child: ManagementSpinner.indeterminate(
                  size: AleraTokens.iconSm,
                  strokeWidth: AleraWebTokens.strokeThin,
                ),
              ),
            if (actions.isNotEmpty)
              ConstrainedBox(
                constraints: BoxConstraints(
                  maxWidth: box.maxWidth * _actionsShare,
                ),
                child: SingleChildScrollView(
                  scrollDirection: .horizontal,
                  reverse: true,
                  child: Row(spacing: AleraTokens.space8, children: actions),
                ),
              ),
            IconAction(
              tooltip: 'Refresh Commits',
              icon: LucideIcons.refreshCw,
              size: AleraWebTokens.stripButtonSize,
              onPressed: busy ? null : onRefresh,
            ),
          ],
        ),
      ),
    );
  }
}
