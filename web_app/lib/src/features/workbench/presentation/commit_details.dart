import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Message and changed files of one commit.
class const CommitDetails({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final MobileWorkspaceGitCommit commit,
  required final VoidCallback onBack,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final base = commit.parents.firstOrNull;
    final files = ref.watch(
      commitFilesProvider(
        runtimeId,
        workspaceId,
        commit: commit.id,
        baseCommit: base,
      ),
    );
    final text = Theme.of(context).textTheme;
    final message = commit.message.trim();
    return ListView(
      children: [
        Row(
          children: [
            IconButton(
              tooltip: 'Back to History',
              onPressed: onBack,
              icon: const Icon(
                LucideIcons.arrowLeft,
                size: AleraTokens.space16,
              ),
            ),
            Expanded(
              child: SelectableText(
                commit.id.substring(0, 7),
                style: AleraTokens.monoStyle,
              ),
            ),
          ],
        ),
        Padding(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space12,
            0,
            AleraTokens.space12,
            AleraTokens.space8,
          ),
          child: Column(
            crossAxisAlignment: .start,
            spacing: AleraTokens.space8,
            children: [
              SelectableText(message.isEmpty ? commit.summary : message),
              Text(
                '${commit.author}, ${dateTimeText(context, .fromMillisecondsSinceEpoch(commit.timestamp * 1000))}',
                style: text.labelMedium?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              if (commit.parents.length > 1)
                const Text('Merge commit. Compared with its first parent.'),
            ],
          ),
        ),
        const Divider(),
        ...switch (files) {
          AsyncValue(isLoading: false, error: final error?) => [
            AleraEmptyState(message: '$error'),
          ],
          AsyncValue(value: final value?) => [
            for (final file in value.items) _file(file, base),
            if (value.items.isEmpty)
              const AleraEmptyState(message: 'No files were changed.'),
            if (value.truncated)
              const Padding(
                padding: EdgeInsets.all(AleraTokens.space12),
                child: Text('Only the first changed files are shown.'),
              ),
          ],
          _ => const [LinearProgressIndicator()],
        },
      ],
    );
  }

  Widget _file(MobileWorkspaceGitChangedFile file, String? base) => ListTile(
    key: ValueKey(file.relativePath),
    dense: true,
    visualDensity: .compact,
    contentPadding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
    title: Text(file.relativePath, overflow: .ellipsis),
    subtitle: Text(
      file.oldPath != null && file.oldPath != file.relativePath
          ? '${file.status} - ${file.oldPath}'
          : file.status,
      overflow: .ellipsis,
    ),
    onTap: () => onOpen(
      .new(path: file.relativePath, commit: commit.id, baseCommit: base),
    ),
  );
}
