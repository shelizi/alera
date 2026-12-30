import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_current_scope_guard.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_picker_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class WorkspaceZipCreateScreen extends ConsumerStatefulWidget {
  const WorkspaceZipCreateScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.client,
    required this.selection,
    required this.isCurrent,
    required this.onMutationAttempted,
  });
  final String hostId;
  final String workspaceId;
  final MobileRuntimeClient client;
  final WorkspaceZipCreateSelection selection;
  final bool Function() isCurrent;
  final VoidCallback onMutationAttempted;

  @override
  ConsumerState<WorkspaceZipCreateScreen> createState() =>
      _WorkspaceZipCreateScreenState();
}

class _WorkspaceZipCreateScreenState
    extends ConsumerState<WorkspaceZipCreateScreen>
    with MobileCurrentScopeGuard<WorkspaceZipCreateScreen> {
  late final TextEditingController _name;
  late String _directory;
  WorkspaceZipCreateReview? _review;
  WorkspaceZipCreateReceipt? _receipt;
  bool _busy = false;
  bool _creating = false;
  bool _uncertain = false;
  String? _notice;
  int _epoch = 0;

  bool get _current => mounted && !currentScopeRetired && widget.isCurrent();
  bool get _editable => _current && !_busy && !_uncertain && _receipt == null;

  @override
  void initState() {
    super.initState();
    _directory = widget.selection.directory;
    _name = TextEditingController(text: widget.selection.suggestedName);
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
      if (_creating) _uncertain = true;
      _notice = _uncertain
          ? 'ZIP result is unconfirmed. Refresh the original Host.'
          : 'Host or selection changed. Reopen ZIP creation.';
    });
  }

  @override
  void dispose() {
    _epoch++;
    _name.dispose();
    super.dispose();
  }

  Future<void> _pickFolder() async {
    if (!_editable) return;
    final epoch = ++_epoch;
    setState(() => _busy = true);
    try {
      final chosen = await Navigator.of(context).push<String>(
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
      if (!_current || epoch != _epoch || chosen == null) return;
      setState(() {
        _directory = chosen;
        _review = null;
        _notice = null;
      });
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _reviewSelection() async {
    final directory = _directory;
    final name = _name.text;
    if (!_editable || widget.selection.destination(directory, name) == null) {
      return;
    }
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _review = null;
      _notice = null;
    });
    try {
      final review = await widget.client.reviewWorkspaceZipCreate(
        workspaceId: widget.workspaceId,
        selection: widget.selection,
        directory: directory,
        name: name,
      );
      if (!_current || epoch != _epoch) return;
      if (review.workspaceId != widget.workspaceId ||
          !identical(review.selection, widget.selection) ||
          review.directory != directory ||
          review.name != name ||
          review.destination != widget.selection.destination(directory, name)) {
        throw const FormatException('ZIP review differs');
      }
      setState(() {
        _review = review;
        _notice = 'Selection and destination reviewed. Confirm to create the ZIP on Host.';
      });
    } on MobileRuntimeConflictException catch (error) {
      if (_current && epoch == _epoch) {
        setState(
          () => _notice = error.code == 'mobile_workspace_zip_exists'
              ? 'Destination already exists. Choose another ZIP name.'
              : 'Selection or destination changed. Review again.',
        );
      }
    } on Object {
      if (_current && epoch == _epoch) {
        setState(
          () => _notice = 'Could not review ZIP. Check the selection, destination and size limits.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _create() async {
    final review = _review;
    if (!_editable ||
        review == null ||
        review.directory != _directory ||
        review.name != _name.text) {
      return;
    }
    final epoch = ++_epoch;
    setState(() {
      _busy = true;
      _creating = true;
      _notice = null;
    });
    try {
      widget.onMutationAttempted();
      final receipt = await widget.client.createWorkspaceZip(review: review);
      if (!_current ||
          epoch != _epoch ||
          receipt.destination != review.destination ||
          receipt.sizeBytes < 22 ||
          receipt.sizeBytes > maxWorkspaceZipSourceBytes ||
          !workspaceZipDigest(receipt.sha256)) {
        throw const FormatException('ZIP result differs');
      }
      setState(() {
        _receipt = receipt;
        _notice = 'ZIP created on Host. Original files are unchanged.';
      });
    } on Object {
      if (mounted) {
        setState(() {
          _uncertain = true;
          _review = null;
          _notice = 'ZIP result is unconfirmed. Return to Explorer and refresh before retrying.';
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _creating = false;
        });
      }
    }
  }

  String _size(int bytes) => bytes < 1024
      ? '$bytes B'
      : bytes < 1024 * 1024
      ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
      : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';

  Future<void> _inventory(WorkspaceZipCreateReview review) async {
    await showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      showDragHandle: true,
      builder: (sheet) => SizedBox(
        height: MediaQuery.sizeOf(sheet).height * .78,
        child: Column(
          children: [
            ListTile(
              title: MobileText(
                'ZIP contents · {count} entries',
                values: {'count': review.entries.length},
              ),
            ),
            const Divider(height: 1),
            Expanded(
              child: ListView.builder(
                itemCount: review.entries.length,
                itemBuilder: (_, index) {
                  final entry = review.entries[index];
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
    final review = _review;
    final destination = widget.selection.destination(_directory, _name.text);
    return PopScope(
      canPop: !_creating,
      child: Scaffold(
        appBar: AppBar(title: const MobileText('Create ZIP on Host')),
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
                      mobileText(context, '{count} selected items', {
                        'count': widget.selection.roots.length,
                      }),
                      style: Theme.of(context).textTheme.titleLarge,
                    ),
                    MobileText(
                      widget.selection.showHidden
                          ? 'Includes eligible hidden files'
                          : 'Excludes hidden files',
                    ),
                    const SizedBox(height: 8),
                    for (final entry in widget.selection.roots)
                      ListTile(
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        leading: Icon(
                          entry.isDirectory
                              ? Icons.folder_outlined
                              : Icons.description_outlined,
                        ),
                        title: Text(entry.name),
                        subtitle: entry.isDirectory
                            ? null
                            : Text(_size(entry.sizeBytes)),
                      ),
                    const Divider(),
                    const MobileText('Save archive in'),
                    TextButton.icon(
                      onPressed: _editable ? _pickFolder : null,
                      icon: const Icon(Icons.folder_open_outlined),
                      label: Text('/$_directory'),
                    ),
                    TextField(
                      key: const ValueKey('workspace-zip-create-name'),
                      controller: _name,
                      enabled: _editable,
                      decoration: InputDecoration(
                        labelText: mobileText(context, 'ZIP filename'),
                        errorText: destination == null
                            ? mobileText(
                                context,
                                'Use a .zip name outside the selected folders',
                              )
                            : null,
                        border: const OutlineInputBorder(),
                      ),
                      onChanged: (_) => setState(() {
                        _review = null;
                        _notice = null;
                      }),
                    ),
                    if (destination != null)
                      Padding(
                        padding: const EdgeInsets.only(top: 8),
                        child: SelectableText('/$destination'),
                      ),
                    const SizedBox(height: 8),
                    const MobileText(
                      'Up to 50 selected items, 1,024 entries and 256 MiB. Existing files are never replaced.',
                    ),
                    if (review != null) ...[
                      const Divider(),
                      Text(
                        mobileText(
                          context,
                          '{files} files · {folders} folders',
                          {
                            'files': review.fileCount,
                            'folders': review.folderCount,
                          },
                        ),
                      ),
                      Text(
                        mobileText(context, 'Original size: {size}', {
                          'size': _size(review.expandedBytes),
                        }),
                      ),
                      OutlinedButton.icon(
                        onPressed: _busy ? null : () => _inventory(review),
                        icon: const Icon(Icons.list),
                        label: const MobileText('View ZIP contents'),
                      ),
                    ],
                    if (_busy) const LinearProgressIndicator(),
                    if (_notice != null)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 12),
                        child: MobileText(_notice!),
                      ),
                    if (_receipt != null)
                      SelectableText(
                        mobileText(context, 'Created: /{path} · {size}', {
                          'path': _receipt!.destination,
                          'size': _size(_receipt!.sizeBytes),
                        }),
                      ),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.all(12),
                child: _receipt != null || _uncertain || currentScopeRetired
                    ? FilledButton(
                        onPressed: _busy
                            ? null
                            : () => Navigator.of(context).pop(),
                        child: const MobileText('Done'),
                      )
                    : _creating
                    ? const MobileText(
                        'Compressing and verifying on Host…',
                        textAlign: TextAlign.center,
                      )
                    : review == null
                    ? FilledButton.icon(
                        key: const ValueKey('workspace-zip-create-review'),
                        onPressed: _editable && destination != null
                            ? _reviewSelection
                            : null,
                        icon: const Icon(Icons.fact_check_outlined),
                        label: const MobileText('Review ZIP'),
                      )
                    : FilledButton.icon(
                        key: const ValueKey('workspace-zip-create-confirm'),
                        onPressed: _editable ? _create : null,
                        icon: const Icon(Icons.folder_zip_outlined),
                        label: const MobileText('Create ZIP'),
                      ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
