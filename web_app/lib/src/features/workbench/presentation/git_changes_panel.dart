import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/changed_files.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Changed files of the selected workspace.
class const GitChangesPanel({
  super.key,
  required final String runtimeId,
  required final WorkspaceSummary workspace,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final provider = workspaceGitStatusProvider(runtimeId, workspace.id);
    final status = ref.watch(provider);
    final changes = changedFiles(status.value?.items ?? const []);
    return Material(
      color: AleraTokens.surface,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(left: AleraTokens.space12),
            child: Row(
              children: [
                Expanded(
                  child: Text(
                    changes.length == 1
                        ? '1 change'
                        : '${changes.length} changes',
                  ),
                ),
                IconButton(
                  tooltip: 'Refresh Changes',
                  onPressed: () => ref.invalidate(provider),
                  icon: const Icon(
                    LucideIcons.refreshCw,
                    size: AleraTokens.space16,
                  ),
                ),
              ],
            ),
          ),
          const Divider(height: 1),
          Expanded(
            child: switch (status) {
              AsyncValue(isLoading: true) => const Center(
                child: CircularProgressIndicator(),
              ),
              AsyncValue(error: final error?) => AleraEmptyState(
                message: '$error',
              ),
              _ when changes.isNotEmpty => ListView.builder(
                itemCount: changes.length,
                itemBuilder: (_, index) {
                  final (item, area) = changes[index];
                  return ListTile(
                    dense: true,
                    visualDensity: .compact,
                    title: Text(item.relativePath, overflow: .ellipsis),
                    subtitle: Text(
                      area == .untracked
                          ? area.label
                          : '${area.label} - ${item.status}',
                    ),
                    onTap: () =>
                        onOpen(.new(path: item.relativePath, area: area)),
                  );
                },
              ),
              _ => const AleraEmptyState(message: 'No changes.'),
            },
          ),
        ],
      ),
    );
  }
}
