import 'package:alera_mobile/remote_client.dart';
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
    title: const Text('Recently Deleted'),
    content: SizedBox(
      width: _width,
      height: _height,
      child: FutureBuilder(
        future: _items,
        builder: (context, snapshot) => switch (snapshot) {
          AsyncSnapshot(error: final error?) => AleraEmptyState(
            message: '$error',
          ),
          AsyncSnapshot(data: final items?) when items.isEmpty =>
            const AleraEmptyState(message: 'Nothing was deleted here.'),
          AsyncSnapshot(data: final items?) => ListView.builder(
            itemCount: items.length,
            itemBuilder: (_, index) => _row(context, items[index]),
          ),
          _ => const Center(child: CircularProgressIndicator()),
        },
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Text('Close'),
      ),
    ],
  );

  Widget _row(BuildContext context, MobileWorkspaceTrashEntry item) {
    final time = DateTime.fromMillisecondsSinceEpoch(item.deletedAtMs);
    final text = MaterialLocalizations.of(context);
    return ListTile(
      key: ValueKey(item.id),
      dense: true,
      contentPadding: EdgeInsets.zero,
      leading: Icon(
        item.isDirectory ? LucideIcons.folder : LucideIcons.file,
        size: AleraTokens.space16,
      ),
      title: Text(item.relativePath),
      subtitle: Text(
        '${text.formatShortDate(time)} '
        '${text.formatTimeOfDay(.fromDateTime(time))}',
      ),
      trailing: TextButton(
        onPressed: _restoring ? null : () => _restore(item),
        child: const Text('Restore'),
      ),
    );
  }
}
