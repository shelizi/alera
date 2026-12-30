part of 'workspace_directory_browser_screen.dart';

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
  WorkspaceRenameMode _mode = WorkspaceRenameMode.affixes;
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
    final plan = planWorkspaceRenames(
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
          DropdownButtonFormField<WorkspaceRenameMode>(
            key: const ValueKey('batch-rename-mode'),
            initialValue: _mode,
            isExpanded: true,
            decoration: InputDecoration(labelText: mobileText(context,'Rename rule')),
            items: const [
              DropdownMenuItem(value: WorkspaceRenameMode.affixes, child: MobileText('Prefix / suffix')),
              DropdownMenuItem(value: WorkspaceRenameMode.numbering, child: MobileText('Numbering')),
              DropdownMenuItem(value: WorkspaceRenameMode.replace, child: MobileText('Replace text')),
            ],
            onChanged: (mode) {
              if (mode != null) setState(() => _mode = mode);
            },
          ),
          if (_mode == WorkspaceRenameMode.affixes) ...[
            _field('batch-rename-prefix', 'Prefix', _prefix, (value) => _prefix = value),
            _field('batch-rename-suffix', 'Suffix', _suffix, (value) => _suffix = value),
          ] else if (_mode == WorkspaceRenameMode.numbering) ...[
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
            List<WorkspaceRenameItem>.unmodifiable(plan.where((item) => item.changed)),
          ),
          child: const MobileText('Review'),
        ),
      ],
    );
  }
}
