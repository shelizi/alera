import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Files whose path matches [query], best match first.
class const FileSearchResults({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final String query,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    // Held here so that changing the query keeps the same index.
    ref.watch(workspaceFileIndexProvider(runtimeId, workspaceId));
    return switch (ref.watch(
      workspaceFileSearchProvider(runtimeId, workspaceId, query),
    )) {
      AsyncValue(isLoading: false, error: final error?) => AleraEmptyState(
        message: '$error',
      ),
      AsyncValue(value: final matches?) when matches.isEmpty =>
        const AleraEmptyState(message: 'No matching files.'),
      AsyncValue(value: final matches?) => ListView.builder(
        itemCount: matches.length,
        itemBuilder: (_, index) {
          final path = matches[index].relativePath;
          final split = path.lastIndexOf('/');
          return ListTile(
            dense: true,
            visualDensity: .compact,
            contentPadding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space12,
            ),
            horizontalTitleGap: AleraTokens.space8,
            minLeadingWidth: AleraTokens.space16,
            leading: const Icon(LucideIcons.file, size: AleraTokens.space16),
            title: Text(path.substring(split + 1), overflow: .ellipsis),
            subtitle: split < 0
                ? null
                : Text(path.substring(0, split), overflow: .ellipsis),
            onTap: () => onOpen(.new(path: path)),
          );
        },
      ),
      _ => const Center(child: CircularProgressIndicator()),
    };
  }
}
