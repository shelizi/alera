part of 'workspace_directory_browser_screen.dart';

enum _RenameMode { affixes, numbering, replace }

class _RenamePlanItem {
  const _RenamePlanItem(this.entry, this.name, this.destination, this.problem);
  final MobileWorkspaceDirectoryEntry entry;
  final String name;
  final String destination;
  final String? problem;

  bool get changed => name != entry.name;
}

/// The preview never reserves an existing name, even when that source is
/// itself selected for renaming. This avoids swaps and cyclic rename plans.
List<_RenamePlanItem> _planRenames({
  required List<MobileWorkspaceDirectoryEntry> entries,
  required String directory,
  required Set<String> existing,
  required _RenameMode mode,
  required bool keepExtension,
  required String prefix,
  required String suffix,
  required String find,
  required String replacement,
  required bool ignoreCase,
  required int? start,
  required int? digits,
  required String separator,
}) {
  final occupied = existing.map((path) => path.toLowerCase()).toSet();
  final proposed = <(MobileWorkspaceDirectoryEntry, String, String, String?)>[];
  final counts = <String, int>{};
  for (var i = 0; i < entries.length; i++) {
    final entry = entries[i];
    final dot = keepExtension && !entry.isDirectory ? entry.name.lastIndexOf('.') : -1;
    final stem = dot > 0 ? entry.name.substring(0, dot) : entry.name;
    final extension = dot > 0 ? entry.name.substring(dot) : '';
    String? error;
    var transformed = stem;
    switch (mode) {
      case _RenameMode.affixes:
        transformed = '$prefix$stem$suffix';
      case _RenameMode.numbering:
        if (start == null || digits == null || start < 0 ||
            start + entries.length - 1 > 999999 || digits < 1 || digits > 6) {
          error = 'Start: 0–999999; digits: 1–6.';
        } else {
          transformed = '${(start + i).toString().padLeft(digits, '0')}$separator$stem';
        }
      case _RenameMode.replace:
        if (find.isEmpty) {
          error = 'Enter text to find.';
        } else {
          // Literal replacement; dollar signs and regex metacharacters are
          // ordinary text, not capture substitutions.
          final pattern = RegExp(RegExp.escape(find), caseSensitive: !ignoreCase);
          transformed = stem.replaceAllMapped(pattern, (_) => replacement);
        }
    }
    final name = '$transformed$extension';
    final path = directory.isEmpty ? name : '$directory/$name';
    final folded = path.toLowerCase();
    if (error == null && (!isSafeMobileWorkspaceFileName(name) ||
        utf8.encode(name).length > 255 || utf8.encode(path).length > 4096)) {
      error = 'Invalid or too long filename.';
    }
    if (error == null && name != entry.name) {
      if (folded == entry.relativePath.toLowerCase()) {
        error = 'Case-only rename is not supported.';
      } else if (occupied.contains(folded)) {
        error = 'Name already exists.';
      }
    }
    counts[folded] = (counts[folded] ?? 0) + 1;
    proposed.add((entry, name, path, error));
  }
  return [
    for (final (entry, name, path, problem) in proposed)
      _RenamePlanItem(entry, name, path,
        problem ?? ((counts[path.toLowerCase()] ?? 0) > 1 ? 'Duplicate destination.' : null)),
  ];
}

class _BatchRenameDialog extends StatefulWidget {
  const _BatchRenameDialog({
    required this.entries,
    required this.directory,
    required this.existing,
  });

  final List<MobileWorkspaceDirectoryEntry> entries;
  final String directory;
  final Set<String> existing;

  @override
  State<_BatchRenameDialog> createState() => _BatchRenameDialogState();
}

class _BatchRenameDialogState extends State<_BatchRenameDialog> {
  _RenameMode _mode = _RenameMode.affixes;
  bool _keepExtension = true;
  bool _ignoreCase = false;
  String _prefix = '';
  String _suffix = '';
  String _find = '';
  String _replace = '';
  String _start = '1';
  String _digits = '2';
  String _separator = '_';

  Widget _field(String key, String label, String value, ValueChanged<String> change, {bool number = false}) =>
      TextFormField(
        key: ValueKey(key),
        initialValue: value,
        maxLength: number ? 6 : 255,
        keyboardType: number ? TextInputType.number : TextInputType.text,
        inputFormatters: number ? [FilteringTextInputFormatter.digitsOnly] : null,
        decoration: InputDecoration(labelText: mobileText(context,label), counterText: ''),
        onChanged: (text) => setState(() => change(text)),
      );

  @override
  Widget build(BuildContext context) {
    final plan = _planRenames(
      entries: widget.entries, directory: widget.directory, existing: widget.existing,
      mode: _mode, keepExtension: _keepExtension, prefix: _prefix, suffix: _suffix,
      find: _find, replacement: _replace, ignoreCase: _ignoreCase,
      start: int.tryParse(_start), digits: int.tryParse(_digits), separator: _separator,
    );
    final changed = plan.where((item) => item.changed).length;
    final problems = plan.where((item) => item.problem != null).length;
    return AlertDialog(
      title: const MobileText('Batch rename'),
      scrollable: true,
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          DropdownButtonFormField<_RenameMode>(
            key: const ValueKey('batch-rename-mode'),
            initialValue: _mode,
            isExpanded: true,
            decoration: InputDecoration(labelText: mobileText(context,'Rename rule')),
            items: const [
              DropdownMenuItem(value: _RenameMode.affixes, child: MobileText('Prefix / suffix')),
              DropdownMenuItem(value: _RenameMode.numbering, child: MobileText('Numbering')),
              DropdownMenuItem(value: _RenameMode.replace, child: MobileText('Replace text')),
            ],
            onChanged: (mode) {
              if (mode != null) setState(() => _mode = mode);
            },
          ),
          if (_mode == _RenameMode.affixes) ...[
            _field('batch-rename-prefix', 'Prefix', _prefix, (value) => _prefix = value),
            _field('batch-rename-suffix', 'Suffix', _suffix, (value) => _suffix = value),
          ] else if (_mode == _RenameMode.numbering) ...[
            _field('batch-rename-start', 'Start number', _start, (value) => _start = value, number: true),
            _field('batch-rename-digits', 'Minimum digits', _digits, (value) => _digits = value, number: true),
            _field('batch-rename-separator', 'Separator', _separator, (value) => _separator = value),
            const MobileText('Numbers follow the preview order.'),
          ] else ...[
            _field('batch-rename-find', 'Find text', _find, (value) => _find = value),
            _field('batch-rename-replace', 'Replace with', _replace, (value) => _replace = value),
            CheckboxListTile(
              contentPadding: EdgeInsets.zero,
              title: const MobileText('Ignore case'),
              value: _ignoreCase,
              onChanged: (value) => setState(() => _ignoreCase = value ?? false),
            ),
          ],
          if (widget.entries.any((item) => !item.isDirectory))
            CheckboxListTile(
              key: const ValueKey('batch-rename-extension'),
              contentPadding: EdgeInsets.zero,
              title: const MobileText('Keep file extensions'),
              value: _keepExtension,
              onChanged: (value) => setState(() => _keepExtension = value ?? true),
            ),
          const Divider(),
Text(mobileText(context,'{changed} to rename · {unchanged} unchanged · {conflicts} conflicts',{'changed':changed,'unchanged':plan.length-changed,'conflicts':problems}),
              key: const ValueKey('batch-rename-summary')),
          const SizedBox(height: 4),
          const MobileText('Preview (loaded names only). The Host checks all destinations before execution.'),
          for (final item in plan) ...[
            const Divider(),
            Text(item.entry.name, key: ValueKey('batch-rename-from-${item.entry.relativePath}')),
Text(item.changed ? '→ ${item.name}' : mobileText(context,'Unchanged'),
                key: ValueKey('batch-rename-to-${item.entry.relativePath}')),
            if (item.problem != null)
              MobileText(item.problem!, style: TextStyle(color: Theme.of(context).colorScheme.error)),
          ],
        ],
      ),
      actions: [
        TextButton(onPressed: () => Navigator.of(context).pop(), child: const MobileText('Cancel')),
        FilledButton(
          onPressed: changed == 0 || problems != 0 ? null : () => Navigator.of(context).pop(
            List<_RenamePlanItem>.unmodifiable(plan.where((item) => item.changed)),
          ),
          child: const MobileText('Review'),
        ),
      ],
    );
  }
}

Future<_BatchPrepared> _prepareBatchRename(
  MobileRuntimeClient client,
  String workspaceId,
  String directory,
  _RenamePlanItem item,
  bool Function() current,
) async {
  final entry = item.entry;
  if (entry.isDirectory) {
    final selected = await _selectBatchSource(client, workspaceId, entry, cut: true);
    if (!current()) throw StateError('Batch scope changed.');
    return _prepareBatchDestination(workspaceId, selected, directory, item.name, item.destination);
  }
  final reviewed = await client.reviewWorkspaceRegularRename(
    workspaceId: workspaceId, relativePath: entry.relativePath, newName: item.name,
  );
  if (reviewed.workspaceId != workspaceId || reviewed.relativePath != entry.relativePath ||
      reviewed.destination != item.destination || reviewed.sizeBytes != entry.sizeBytes) {
    throw StateError('File rename review changed.');
  }
  return _BatchPrepared(
    source: entry.relativePath, destination: item.destination,
details:'{count} bytes',detailValues:{'count':reviewed.sizeBytes},
    execute: () async {
      final receipt = await client.renameWorkspaceRegularFile(reviewed);
      if (receipt != item.destination) throw StateError('Unexpected rename receipt.');
    },
  );
}
