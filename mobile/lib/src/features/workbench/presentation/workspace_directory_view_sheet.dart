import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:flutter/material.dart';

enum MobileExplorerDisplayMode { details, compact, grid }

String directorySortLabel(MobileWorkspaceDirectorySort sort) => switch (sort) {
  MobileWorkspaceDirectorySort.name => 'Name',
  MobileWorkspaceDirectorySort.size => 'Size',
  MobileWorkspaceDirectorySort.extension => 'Extension',
  MobileWorkspaceDirectorySort.modified => 'Modified',
};

String directoryKindLabel(MobileWorkspaceDirectoryKind kind) => switch (kind) {
  MobileWorkspaceDirectoryKind.all => 'All items',
  MobileWorkspaceDirectoryKind.folders => 'Folders',
  MobileWorkspaceDirectoryKind.files => 'Files',
};

String directoryDisplayLabel(MobileExplorerDisplayMode mode) => switch (mode) {
  MobileExplorerDisplayMode.details => 'Details',
  MobileExplorerDisplayMode.compact => 'Compact',
  MobileExplorerDisplayMode.grid => 'Grid',
};

class WorkspaceDirectoryViewSheet extends StatefulWidget {
  const WorkspaceDirectoryViewSheet({
    super.key,
    required this.view,
    required this.display,
    required this.supportsView,
  });
  final MobileWorkspaceDirectoryView view;
  final MobileExplorerDisplayMode display;
  final bool supportsView;

  @override
  State<WorkspaceDirectoryViewSheet> createState() =>
      _WorkspaceDirectoryViewSheetState();
}

class _WorkspaceDirectoryViewSheetState
    extends State<WorkspaceDirectoryViewSheet> {
  late var _sort = widget.view.sort;
  late var _descending = widget.view.descending;
  late var _foldersFirst = widget.view.foldersFirst;
  late var _kind = widget.view.kind;
  late var _display = widget.display;
  late final _name = TextEditingController(text: widget.view.nameContains);
  late final _extension = TextEditingController(text: widget.view.extension);

  @override
  void dispose() {
    _name.dispose();
    _extension.dispose();
    super.dispose();
  }

  MobileWorkspaceDirectoryView get _view => widget.supportsView
      ? MobileWorkspaceDirectoryView(
          sort: _sort,
          descending: _descending,
          foldersFirst: _foldersFirst,
          kind: _kind,
          nameContains: _name.text,
          extension: _extension.text.trim(),
        )
      : const MobileWorkspaceDirectoryView();

  void _reset() => Navigator.of(context).pop((
    const MobileWorkspaceDirectoryView(),
    MobileExplorerDisplayMode.details,
  ));

  @override
  Widget build(BuildContext context) {
    final view = _view;
    return AlertDialog(
      title: const MobileText('Folder view'),
      scrollable: true,
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          DropdownButtonFormField<MobileExplorerDisplayMode>(
            key: const ValueKey('directory-display-mode'),
            initialValue: _display,
            isExpanded: true,
            decoration: InputDecoration(
              labelText: mobileText(context, 'Display'),
            ),
            items: [
              for (final mode in MobileExplorerDisplayMode.values)
                DropdownMenuItem(
                  value: mode,
                  child: MobileText(directoryDisplayLabel(mode)),
                ),
            ],
            onChanged: (mode) {
              if (mode != null) setState(() => _display = mode);
            },
          ),
          if (widget.supportsView) ...[
            const SizedBox(height: 8),
            DropdownButtonFormField<MobileWorkspaceDirectorySort>(
              key: const ValueKey('directory-sort-mode'),
              initialValue: _sort,
              isExpanded: true,
              decoration: InputDecoration(
                labelText: mobileText(context, 'Sort by'),
              ),
              items: [
                for (final sort in MobileWorkspaceDirectorySort.values)
                  DropdownMenuItem(
                    value: sort,
                    child: MobileText(directorySortLabel(sort)),
                  ),
              ],
              onChanged: (sort) {
                if (sort != null) setState(() => _sort = sort);
              },
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const MobileText('Descending'),
              value: _descending,
              onChanged: (value) => setState(() => _descending = value),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const MobileText('Folders first'),
              value: _foldersFirst,
              onChanged: (value) => setState(() => _foldersFirst = value),
            ),
            DropdownButtonFormField<MobileWorkspaceDirectoryKind>(
              key: const ValueKey('directory-filter-kind'),
              initialValue: _kind,
              isExpanded: true,
              decoration: InputDecoration(
                labelText: mobileText(context, 'Type filter'),
              ),
              items: [
                for (final kind in MobileWorkspaceDirectoryKind.values)
                  DropdownMenuItem(
                    value: kind,
                    child: MobileText(directoryKindLabel(kind)),
                  ),
              ],
              onChanged: (kind) {
                if (kind != null) {
                  setState(() {
                    _kind = kind;
                    if (kind == MobileWorkspaceDirectoryKind.folders) {
                      _extension.clear();
                    }
                  });
                }
              },
            ),
            TextField(
              key: const ValueKey('directory-filter-name'),
              controller: _name,
              maxLength: 256,
              decoration: InputDecoration(
                labelText: mobileText(context, 'Name contains'),
                counterText: '',
              ),
              onChanged: (_) => setState(() {}),
            ),
            TextField(
              key: const ValueKey('directory-filter-extension'),
              controller: _extension,
              enabled: _kind != MobileWorkspaceDirectoryKind.folders,
              maxLength: 64,
              decoration: InputDecoration(
                labelText: mobileText(
                  context,
                  'Extension (e.g. png or tar.gz)',
                ),
                counterText: '',
              ),
              onChanged: (_) => setState(() {}),
            ),
            if (!view.valid)
              MobileText(
                'Use a valid filename fragment and extension without a leading dot.',
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            const SizedBox(height: 8),
            const MobileText(
              'Applies to every item in this folder before paging. The Explorer search field searches filenames across the whole workspace.',
            ),
          ] else
            const Padding(
              padding: EdgeInsets.only(top: 12),
              child: MobileText(
                'Update the paired Host to enable sorting and filtering. Display modes work with this Host.',
              ),
            ),
        ],
      ),
      actions: [
        TextButton(onPressed: _reset, child: const MobileText('Reset view')),
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const MobileText('Cancel'),
        ),
        FilledButton(
          onPressed: view.valid
              ? () => Navigator.of(context).pop((view, _display))
              : null,
          child: const MobileText('Apply'),
        ),
      ],
    );
  }
}
