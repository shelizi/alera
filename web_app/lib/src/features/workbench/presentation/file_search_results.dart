import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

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
        message: context.tr(errorText(error)),
      ),
      AsyncValue(value: final matches?) when matches.isEmpty => AleraEmptyState(
        message: context.tr('No matching files.'),
      ),
      AsyncValue(value: final matches?) => ListView.builder(
        itemCount: matches.length,
        itemBuilder: (_, index) {
          final path = matches[index].relativePath;
          final split = path.lastIndexOf('/');
          return PathDraggable(
            path: path,
            child: ListTile(
              dense: true,
              visualDensity: .compact,
              contentPadding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              horizontalTitleGap: AleraTokens.space8,
              minLeadingWidth: AleraTokens.space16,
              leading: FileIcon(path: path),
              title: Text(path.substring(split + 1), overflow: .ellipsis),
              subtitle: split < 0
                  ? null
                  : Text(path.substring(0, split), overflow: .ellipsis),
              onTap: () => onOpen(.new(path: path)),
            ),
          );
        },
      ),
      _ => const Center(child: ManagementSpinner.indeterminate()),
    };
  }
}
