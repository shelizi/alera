import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/domain/path_tree.dart';
import 'package:alera_web/src/features/workbench/presentation/change_list.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The files of a commit or a comparison, to look at one or at all of them.
class const ChangedFileTree({
  super.key,
  required final List<MobileWorkspaceGitChangedFile> files,

  /// A path, or empty for all changes.
  required final String selected,
  required final ValueChanged<String> onSelect,
}) extends StatefulWidget {
  @override
  State<ChangedFileTree> createState() => _ChangedFileTreeState();
}

class _ChangedFileTreeState extends State<ChangedFileTree> {
  static const _statuses = [
    (null, 'All', 'All Changed Files'),
    ('added', 'A', 'Added Files'),
    ('modified', 'M', 'Modified Files'),
    ('deleted', 'D', 'Deleted Files'),
    ('renamed', 'R', 'Renamed Files'),
    ('copied', 'C', 'Copied Files'),
  ];

  final _search = TextEditingController();
  final _collapsed = <String>{};
  String? _status;

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  List<PathTreeRow<MobileWorkspaceGitChangedFile>> _rows() {
    final search = _search.text.trim().toLowerCase();
    final rows = pathTree([
      for (final file in widget.files)
        if ((_status == null || file.status == _status) &&
            file.relativePath.toLowerCase().contains(search))
          (file.relativePath, file),
    ]);
    // Folders come before what is in them.
    final hidden = <String>{};
    return rows.where((row) {
      final cut = row.path.lastIndexOf('/');
      final folder = cut < 0 ? '' : row.path.substring(0, cut);
      final shown = !_collapsed.contains(folder) && !hidden.contains(folder);
      if (!shown && row.value == null) hidden.add(row.path);
      return shown;
    }).toList();
  }

  @override
  Widget build(BuildContext context) {
    final rows = _rows();
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        _row(
          selected: widget.selected.isEmpty,
          onTap: () => widget.onSelect(''),
          height: AleraWebTokens.denseFieldHeight,
          children: [
            const Icon(LucideIcons.gitCompareArrows, size: AleraTokens.space16),
            const Expanded(child: Tr('All changes')),
          ],
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
          child: DenseField(
            controller: _search,
            hintText: 'Filter changed files',
            onChanged: (_) => setState(() {}),
          ),
        ),
        Padding(
          padding: const EdgeInsets.all(AleraTokens.space8),
          child: Row(
            spacing: AleraTokens.space2,
            children: [
              for (final (status, label, tooltip) in _statuses)
                Expanded(
                  child: Tooltip(
                    message: context.tr(tooltip),
                    child: _row(
                      selected: _status == status,
                      onTap: () => setState(() => _status = status),
                      height: AleraTokens.space24,
                      children: [
                        Expanded(
                          child: Tr(
                            label,
                            maxLines: 1,
                            textAlign: .center,
                            style: Theme.of(context).textTheme.labelSmall,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: ListView.builder(
            itemExtent: AleraWebTokens.stripButtonSize,
            itemCount: rows.length,
            itemBuilder: (context, index) => _file(rows[index]),
          ),
        ),
      ],
    );
  }

  Widget _file(PathTreeRow<MobileWorkspaceGitChangedFile> row) {
    final file = row.value;
    final open = !_collapsed.contains(row.path);
    return _row(
      key: ValueKey((row.path, file == null)),
      selected: file != null && file.relativePath == widget.selected,
      depth: row.depth,
      onTap: file != null
          ? () => widget.onSelect(file.relativePath)
          : () => setState(
              () =>
                  open ? _collapsed.add(row.path) : _collapsed.remove(row.path),
            ),
      children: [
        if (file == null)
          Icon(
            open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
            size: AleraWebTokens.iconMd,
            color: AleraTokens.foregroundMuted,
          )
        else
          FileIcon(path: row.path, size: AleraWebTokens.iconMd),
        Expanded(
          child: Tooltip(
            message: row.path,
            child: Text(
              row.name,
              maxLines: 1,
              overflow: .ellipsis,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        ),
        if (file != null) ChangeStatus(file.status),
      ],
    );
  }

  Widget _row({
    Key? key,
    required bool selected,
    required VoidCallback onTap,
    required List<Widget> children,
    int depth = 0,
    double? height,
  }) => Material(
    key: key,
    color: selected ? AleraTokens.surfaceVariant : Colors.transparent,
    child: InkWell(
      onTap: onTap,
      child: Container(
        height: height,
        padding: EdgeInsets.only(
          left: AleraTokens.space8 + depth * AleraTokens.space12,
          right: AleraTokens.space8,
        ),
        child: Row(spacing: AleraTokens.space6, children: children),
      ),
    ),
  );
}
