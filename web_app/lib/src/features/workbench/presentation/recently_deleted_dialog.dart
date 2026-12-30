import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_actions.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Deleted files and folders the Host still keeps.
class const RecentlyDeletedDialog({
  super.key,
  required final WorkspaceFileActions actions,
  required final VoidCallback onRestored,
}) extends StatefulWidget {
  @override
  State<RecentlyDeletedDialog> createState() => _RecentlyDeletedDialogState();
}

class _RecentlyDeletedDialogState extends State<RecentlyDeletedDialog> {
  static const _width = 480.0;
  static const _height = 360.0;

  late var _items = widget.actions.deleted();
  bool _restoring = false;

  Future<void> _restore(MobileWorkspaceTrashEntry item) async {
    setState(() => _restoring = true);
    try {
      await widget.actions.restore(item);
      widget.onRestored();
    } on Object catch (error) {
      if (mounted) showError(context, error);
    }
    if (!mounted) return;
    final items = widget.actions.deleted();
    setState(() {
      _restoring = false;
      _items = items;
    });
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Tr('Recently Deleted'),
    content: SizedBox(
      width: _width,
      height: _height,
      child: FutureBuilder(
        future: _items,
        builder: (context, snapshot) => switch (snapshot) {
          AsyncSnapshot(error: final error?) => AleraEmptyState(
            message: context.tr(errorText(error)),
          ),
          AsyncSnapshot(data: final items?) when items.isEmpty =>
            AleraEmptyState(message: context.tr('Nothing was deleted here.')),
          AsyncSnapshot(data: final items?) => ListView.builder(
            itemCount: items.length,
            itemBuilder: (_, index) => _row(context, items[index]),
          ),
          _ => const Center(child: ManagementSpinner.indeterminate()),
        },
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Tr('Close'),
      ),
    ],
  );

  Widget _row(BuildContext context, MobileWorkspaceTrashEntry item) {
    final time = DateTime.fromMillisecondsSinceEpoch(item.deletedAtMs);
    return ListTile(
      key: ValueKey(item.id),
      dense: true,
      contentPadding: EdgeInsets.zero,
      leading: Icon(
        item.isDirectory ? LucideIcons.folder : LucideIcons.file,
        size: AleraTokens.space16,
      ),
      title: Text(item.relativePath),
      subtitle: Text(dateTimeText(context, time)),
      trailing: TextButton(
        onPressed: _restoring ? null : () => _restore(item),
        child: const Tr('Restore'),
      ),
    );
  }
}
