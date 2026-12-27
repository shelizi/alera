import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/workspace_git_actions.dart';
import 'package:alera_web/src/features/workbench/domain/source_control.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

IconData sourceControlIcon(SourceControlAction action) => switch (action) {
  .commit => LucideIcons.gitCommitHorizontal,
  .commitPush || .push => LucideIcons.arrowUp,
  .commitSync || .sync => LucideIcons.refreshCw,
  .stageAll => LucideIcons.listPlus,
  .unstageAll => LucideIcons.listMinus,
  .discardAll => LucideIcons.undo2,
  .fetch => LucideIcons.cloudDownload,
  .pull => LucideIcons.arrowDown,
  .publish => LucideIcons.cloudUpload,
  .stashes => LucideIcons.archive,
};

/// The message of the next commit.
class const CommitMessageField({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CommitMessageField> createState() => _CommitMessageFieldState();
}

class _CommitMessageFieldState extends ConsumerState<CommitMessageField> {
  late final _provider = commitMessageProvider(
    widget.runtimeId,
    widget.workspaceId,
  );
  late final _message = TextEditingController(text: ref.read(_provider));

  @override
  void dispose() {
    _message.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(_provider, (_, message) {
      if (message != _message.text) _message.text = message;
    });
    return TextField(
      controller: _message,
      minLines: 2,
      maxLines: 6,
      style: Theme.of(context).textTheme.bodySmall,
      onChanged: ref.read(_provider.notifier).write,
      decoration: InputDecoration(hintText: context.tr('Commit message')),
    );
  }
}

/// The next step for these changes, and a menu with all others.
class const SourceControlButton({
  super.key,
  required final SourceControlState state,
  required final bool busy,
  required final bool hasMessage,
  required final ValueChanged<SourceControlAction> onAction,
}) extends StatelessWidget {
  static const _groups = <List<SourceControlAction>>[
    [.commit, .commitPush, .commitSync],
    [.stageAll, .unstageAll, .discardAll],
    [.fetch, .pull, .push, .sync, .publish],
    [.stashes],
  ];

  bool _ready(SourceControlAction action) =>
      !busy &&
      state.allows(action) &&
      (hasMessage || !_groups.first.contains(action));

  @override
  Widget build(BuildContext context) {
    final primary = state.primary;
    final count = switch (primary) {
      .commit => state.staged.length,
      .pull => state.behind,
      .push => state.ahead,
      .stageAll => state.stageable.length,
      _ => 0,
    };
    final ready = _ready(primary);
    final style = FilledButton.styleFrom(
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
      minimumSize: const Size(0, AleraWebTokens.stripButtonSize),
      tapTargetSize: .shrinkWrap,
    );
    const end = Radius.circular(AleraTokens.radiusMd);
    RoundedRectangleBorder side({required bool left}) => RoundedRectangleBorder(
      borderRadius: .horizontal(
        left: left ? end : .zero,
        right: left ? .zero : end,
      ),
    );
    return SizedBox(
      height: AleraWebTokens.stripButtonSize,
      child: Row(
        crossAxisAlignment: .stretch,
        spacing: 1,
        children: [
          Expanded(
            child: Tooltip(
              message:
                  primary == .commit && !hasMessage && state.allows(primary)
                  ? context.tr('Write a commit message first')
                  : context.tr(primary.label),
              child: FilledButton.icon(
                style: style.copyWith(
                  shape: WidgetStatePropertyAll(side(left: true)),
                ),
                onPressed: ready ? () => onAction(primary) : null,
                icon: Icon(
                  sourceControlIcon(primary),
                  size: AleraWebTokens.iconMd,
                ),
                label: Text(
                  [
                    context.tr(primary.label),
                    if (count > 0) '($count)',
                  ].join(' '),
                  overflow: .ellipsis,
                ),
              ),
            ),
          ),
          Builder(
            builder: (button) => Tooltip(
              message: context.tr('Source Control Actions'),
              child: FilledButton(
                style: style.copyWith(
                  shape: WidgetStatePropertyAll(side(left: false)),
                ),
                onPressed: () => showMenuBelow(button, [
                  for (final (index, group) in _groups.indexed) ...[
                    if (index > 0) MenuEntry.divider,
                    for (final action in group)
                      .new(
                        label: action.label,
                        icon: sourceControlIcon(action),
                        onSelected: _ready(action)
                            ? () => onAction(action)
                            : null,
                      ),
                  ],
                ]),
                child: const Icon(
                  LucideIcons.chevronDown,
                  size: AleraWebTokens.iconMd,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
