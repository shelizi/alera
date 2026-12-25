import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

class const WorkspaceSidebar({
  super.key,
  required final String runtimeId,
  required final String? selectedId,
  required final ValueChanged<WorkspaceSummary> onSelected,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final catalog = ref.watch(hostCatalogProvider(runtimeId)).value;
    if (catalog == null) return const SizedBox.shrink();
    if (catalog.projects.isEmpty) {
      return const AleraEmptyState(message: 'This Host has no projects yet.');
    }
    return Material(
      color: AleraTokens.surface,
      child: ListView(
        padding: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
        children: [
          for (final project in catalog.projects) ...[
            Padding(
              padding: const EdgeInsets.fromLTRB(
                AleraTokens.space12,
                AleraTokens.space12,
                AleraTokens.space12,
                AleraTokens.space4,
              ),
              child: Text(
                project.name,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.labelMedium
                    ?.copyWith(color: AleraTokens.foregroundMuted),
              ),
            ),
            for (final workspace in catalog.workspacesOf(project.id))
              ListTile(
                dense: true,
                visualDensity: .compact,
                selected: workspace.id == selectedId,
                selectedTileColor: AleraTokens.accentSubtle,
                leading: Icon(
                  workspace.isMain
                      ? LucideIcons.folderGit2
                      : LucideIcons.gitBranch,
                  size: AleraTokens.space16,
                ),
                title: Text(workspace.name, overflow: .ellipsis),
                subtitle: workspace.branch == null
                    ? null
                    : Text(workspace.branch!, overflow: .ellipsis),
                onTap: () => onSelected(workspace),
              ),
          ],
        ],
      ),
    );
  }
}
