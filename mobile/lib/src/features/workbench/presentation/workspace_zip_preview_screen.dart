import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_current_scope_guard.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_picker_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class WorkspaceZipPreviewScreen extends ConsumerStatefulWidget {
  const WorkspaceZipPreviewScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.entry,
    required this.client,
    required this.isCurrent,
    required this.onMutationAttempted,
    this.onExport,
  });

  final String hostId;
  final String workspaceId;
  final MobileWorkspaceDirectoryEntry entry;
  final MobileRuntimeClient client;
  final bool Function() isCurrent;
  final VoidCallback onMutationAttempted;
  final Future<void> Function()? onExport;

  @override
  ConsumerState<WorkspaceZipPreviewScreen> createState() =>
      _WorkspaceZipPreviewScreenState();
}

class _WorkspaceZipPreviewScreenState
    extends ConsumerState<WorkspaceZipPreviewScreen>
    with MobileCurrentScopeGuard<WorkspaceZipPreviewScreen> {
  late final TextEditingController _name;
  late String _directory;
  WorkspaceZipInventory? _inventory;
  WorkspaceZipDestinationReview? _review;
  bool _busy = false;
  bool _extracting = false;
  bool _uncertain = false;
  int _epoch = 0;
  String? _created;
  String? _notice;

  bool get _current => mounted && !currentScopeRetired && widget.isCurrent();
  bool get _editable => _current && !_busy && !_uncertain && _created == null;

  @override
  void initState() {
    super.initState();
    final path = widget.entry.relativePath;
    final index = path.lastIndexOf('/');
    _directory = index < 0 ? '' : path.substring(0, index);
    final stem = widget.entry.name.length > 4
        ? widget.entry.name.substring(0, widget.entry.name.length - 4)
        : 'archive';
    _name = TextEditingController(text: stem);
    watchCurrentScope(
      isCurrent: () => widget.isCurrent(),
      onScopeLost: _retireScope,
    );
  }

  void _checkScope() => checkCurrentScope();

  void _retireScope() {
    setState(() {
      _epoch++;
      _review = null;
      if (_extracting) _uncertain = true;
      _notice = _uncertain
          ? 'Extraction result is unconfirmed. Refresh the original Host.'
          : 'Host or folder changed. Reopen the ZIP.';
    });
  }

  @override
  void dispose() {
    _epoch++;
    _name.dispose();
    super.dispose();
  }

  Future<void> _inspect() async {
    if (!_editable || !canInspectWorkspaceZip(widget.entry)) return;
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _inventory = null;
      _review = null;
      _notice = null;
    });
    try {
      final value = await widget.client.inspectWorkspaceZip(
        workspaceId: widget.workspaceId,
        entry: widget.entry,
      );
      if (!_current || _epoch != epoch) return;
      if (value.relativePath != widget.entry.relativePath ||
          value.sizeBytes != widget.entry.sizeBytes) {
        throw const FormatException('ZIP source scope differs');
      }
      setState(() => _inventory = value);
    } on Object {
      if (_current && _epoch == epoch) {
        setState(
          () => _notice = 'Could not inspect ZIP. Unsupported, changed, corrupt or unsafe archives are refused.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _chooseDirectory() async {
    if (!_editable || _inventory == null) return;
    final epoch = ++_epoch;
    setState(() => _busy = true);
    try {
      final directory = await Navigator.of(context).push<String>(
        MaterialPageRoute(
          builder: (_) => WorkspaceDirectoryPickerScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            sourceDirectory: _directory,
            fileName: _name.text,
            allowSourceDirectory: true,
            allowCreateFolder: false,
          ),
        ),
      );
      if (!_current ||
          _epoch != epoch ||
          directory == null ||
          !validWorkspaceDirectoryPlace(directory)) {
        return;
      }
      setState(() {
        _directory = directory;
        _review = null;
        _notice = null;
      });
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _reviewDestination() async {
    final inventory = _inventory;
    final directory = _directory;
    final name = _name.text;
    if (!_editable ||
        inventory == null ||
        workspaceZipDestination(directory, name, inventory) == null) {
      return;
    }
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _review = null;
      _notice = null;
    });
    try {
      final reviewed = await widget.client.reviewWorkspaceZipDestination(
        workspaceId: widget.workspaceId,
        inventory: inventory,
        directory: directory,
        name: name,
      );
      if (!_current || _epoch != epoch) return;
      if (reviewed.workspaceId != widget.workspaceId ||
          !identical(reviewed.inventory, inventory) ||
          reviewed.directory != directory ||
          reviewed.name != name ||
          reviewed.destination !=
              workspaceZipDestination(directory, name, inventory)) {
        throw const FormatException('ZIP destination differs');
      }
      setState(() {
        _review = reviewed;
        _notice = 'Reviewed destination is free. Confirm to extract the complete ZIP into a new folder.';
      });
    } on MobileRuntimeConflictException catch (error) {
      if (_current && _epoch == epoch) {
        setState(
          () => _notice = error.code == 'mobile_workspace_zip_exists'
              ? 'Destination already exists. Choose a different folder name.'
              : 'Could not review destination. Inspect the ZIP again if it changed.',
        );
      }
    } on Object {
      if (_current && _epoch == epoch) {
        setState(
          () => _notice = 'Could not review destination. Inspect the ZIP again if it changed.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _extract() async {
    final reviewed = _review;
    if (!_editable ||
        reviewed == null ||
        reviewed.directory != _directory ||
        reviewed.name != _name.text ||
        !identical(reviewed.inventory, _inventory)) {
      return;
    }
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _extracting = true;
      _notice = null;
    });
    try {
      widget.onMutationAttempted();
      final result = await widget.client.extractWorkspaceZip(review: reviewed);
      if (!_current || _epoch != epoch || result != reviewed.destination) {
        throw const FormatException('Extraction receipt differs');
      }
      setState(() {
        _created = result;
        _notice = 'ZIP extracted. The source archive was kept.';
      });
    } on Object {
      if (mounted) {
        setState(() {
          _uncertain = true;
          _review = null;
          _notice = 'Extraction result is not confirmed. Return to Explorer and refresh before retrying.';
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _extracting = false;
        });
      }
    }
  }

  String _size(int bytes) => bytes < 1024
      ? '$bytes B'
      : bytes < 1024 * 1024
      ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
      : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';

  Future<void> _showInventory(WorkspaceZipInventory inventory) async {
    await showModalBottomSheet<void>(
      context: context,
      useSafeArea: true,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (sheet) => SizedBox(
        height: MediaQuery.sizeOf(sheet).height * .78,
        child: Column(
          children: [
            ListTile(
              title: MobileText(
                'ZIP contents · {count} entries',
                values: {'count': inventory.entries.length},
              ),
            ),
            const Divider(height: 1),
            Expanded(
              child: ListView.builder(
                itemCount: inventory.entries.length,
                itemBuilder: (_, index) {
                  final entry = inventory.entries[index];
                  return ListTile(
                    dense: true,
                    leading: Icon(
                      entry.isDirectory
                          ? Icons.folder_outlined
                          : Icons.description_outlined,
                    ),
                    title: Text(entry.relativePath),
                    subtitle: entry.isDirectory
                        ? null
                        : Text(_size(entry.sizeBytes)),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(
      hostConnectionControllerProvider(widget.hostId),
      (_, _) => _checkScope(),
    );
    final inventory = _inventory;
    final destination = inventory == null
        ? null
        : workspaceZipDestination(_directory, _name.text, inventory);
    final reviewed = _review;
    return PopScope(
      canPop: !_extracting,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('ZIP preview'),
          actions: [
            if (widget.onExport != null)
              IconButton(
                tooltip: mobileText(context, 'Download / export file'),
                icon: const Icon(Icons.file_download_outlined),
                onPressed: _current && !_busy ? () => widget.onExport!() : null,
              ),
          ],
        ),
        body: SafeArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(
                child: ListView(
                  padding: const EdgeInsets.all(16),
                  children: [
                    const Icon(Icons.folder_zip_outlined, size: 48),
                    Text(
                      widget.entry.name,
                      style: Theme.of(context).textTheme.titleLarge,
                      textAlign: TextAlign.center,
                    ),
                    Text(
                      _size(widget.entry.sizeBytes),
                      textAlign: TextAlign.center,
                    ),
                    if (_busy) const LinearProgressIndicator(),
                    if (_notice != null)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 12),
                        child: MobileText(_notice!),
                      ),
                    if (inventory != null) ...[
                      const SizedBox(height: 12),
                      Text(
                        mobileText(
                          context,
                          '{files} files · {folders} folders',
                          {
                            'files': inventory.fileCount,
                            'folders': inventory.folderCount,
                          },
                        ),
                      ),
                      Text(
                        mobileText(context, 'Expanded size: {size}', {
                          'size': _size(inventory.expandedBytes),
                        }),
                      ),
                      OutlinedButton.icon(
                        onPressed: _busy
                            ? null
                            : () => _showInventory(inventory),
                        icon: const Icon(Icons.list),
                        label: const MobileText('View ZIP contents'),
                      ),
                      const Divider(),
                      const MobileText('Extract into a new folder'),
                      TextButton.icon(
                        onPressed: _editable ? _chooseDirectory : null,
                        icon: const Icon(Icons.folder_open_outlined),
                        label: Text('/$_directory'),
                      ),
                      TextField(
                        key: const ValueKey('workspace-zip-destination-name'),
                        controller: _name,
                        enabled: _editable,
                        decoration: InputDecoration(
                          labelText: mobileText(context, 'New folder name'),
                          errorText: destination == null
                              ? mobileText(
                                  context,
                                  'Enter a safe new folder name',
                                )
                              : null,
                          border: const OutlineInputBorder(),
                        ),
                        onChanged: (_) => setState(() {
                          _review = null;
                          _notice = null;
                        }),
                      ),
                      if (destination != null) ...[
                        const SizedBox(height: 8),
                        SelectableText('/$destination'),
                      ],
                      const SizedBox(height: 8),
                      const MobileText(
                        'Existing files and folders are never replaced. The ZIP source is preserved.',
                      ),
                      if (_editable)
                        TextButton(
                          onPressed: _inspect,
                          child: const MobileText('Inspect again'),
                        ),
                    ],
                    if (_created != null)
                      SelectableText(
                        mobileText(context, 'Created: /{path}', {
                          'path': _created,
                        }),
                      ),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.all(12),
                child: _created != null || _uncertain || currentScopeRetired
                    ? FilledButton(
                        onPressed: _busy
                            ? null
                            : () => Navigator.of(context).pop(),
                        child: const MobileText('Done'),
                      )
                    : _extracting
                    ? const MobileText(
                        'Extracting and verifying on Host…',
                        textAlign: TextAlign.center,
                      )
                    : inventory == null
                    ? FilledButton.icon(
                        onPressed: _editable ? _inspect : null,
                        icon: const Icon(Icons.fact_check_outlined),
                        label: const MobileText('Inspect ZIP'),
                      )
                    : reviewed == null
                    ? FilledButton.icon(
                        onPressed: _editable && destination != null
                            ? _reviewDestination
                            : null,
                        icon: const Icon(Icons.checklist),
                        label: const MobileText('Review destination'),
                      )
                    : FilledButton.icon(
                        onPressed: _editable ? _extract : null,
                        icon: const Icon(Icons.folder_zip_outlined),
                        label: const MobileText('Extract ZIP'),
                      ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
