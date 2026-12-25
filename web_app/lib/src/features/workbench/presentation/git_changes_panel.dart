import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Read-only list of changed files in the selected workspace.
class const GitChangesPanel({
  super.key,
  required final String runtimeId,
  required final WorkspaceSummary workspace,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final provider = workspaceGitStatusProvider(runtimeId, workspace.id);
    final status = ref.watch(provider);
    return Material(
      color: AleraTokens.surface,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(left: AleraTokens.space12),
            child: Row(
              children: [
                const Expanded(child: Text('Changes')),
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
              AsyncValue(value: final status?) when status.items.isNotEmpty =>
                ListView.builder(
                  itemCount: status.items.length,
                  itemBuilder: (_, index) => ListTile(
                    dense: true,
                    visualDensity: .compact,
                    title: Text(
                      status.items[index].relativePath,
                      overflow: .ellipsis,
                    ),
                    subtitle: Text(status.items[index].status),
                  ),
                ),
              _ => const AleraEmptyState(message: 'No changes.'),
            },
          ),
        ],
      ),
    );
  }
}
