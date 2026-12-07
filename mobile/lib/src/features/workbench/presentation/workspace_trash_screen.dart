import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Both recovery stores are scoped to the paired Host. A refreshed connection
/// must be reviewed again; restoring never replaces an existing path.
class WorkspaceTrashScreen extends ConsumerStatefulWidget {
  const WorkspaceTrashScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
  });

  final String hostId;
  final String workspaceId;

  @override
  ConsumerState<WorkspaceTrashScreen> createState() =>
      _WorkspaceTrashScreenState();
}

class _RecoverySnapshot {
  const _RecoverySnapshot(this.client, this.text, this.native, this.errors);
  final MobileRuntimeClient client;
  final MobileWorkspaceTrashList? text;
  final MobileWorkspaceTrashList? native;
  final List<String> errors;

  List<MobileWorkspaceTrashEntry> get items => [
    ...?native?.items,
    ...?text?.items,
  ]..sort((a, b) => b.deletedAtMs.compareTo(a.deletedAtMs));
}

class _WorkspaceTrashScreenState extends ConsumerState<WorkspaceTrashScreen> {
  static final Logger _logger = Logger('WorkspaceTrashScreen');
  late Future<_RecoverySnapshot> _trash;
  String? _restoringId;
  bool _confirming = false;

  @override
  void initState() {
    super.initState();
    _trash = _load();
  }

  Future<_RecoverySnapshot> _load() async {
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    MobileWorkspaceTrashList? text;
    MobileWorkspaceTrashList? native;
    final errors = <String>[];
    // Keep legacy recovery available even if the native store has a problem.
    if (client.supportsWorkspaceTextTrash) {
      try {
        text = await client.listWorkspaceTextTrash(widget.workspaceId);
      } on Object catch (error, trace) {
        _logger.warning('Could not list text recovery', error, trace);
        errors.add('Unable to list text recovery files.');
      }
    }
    if (client.supportsWorkspaceNativeTrash) {
      try {
        native = await client.listWorkspaceNativeTrash(widget.workspaceId);
      } on Object catch (error, trace) {
        _logger.warning('Could not list native recovery', error, trace);
        errors.add('Unable to list native recovery items.');
      }
    }
    return _RecoverySnapshot(client, text, native, errors);
  }

  void _refresh() {
    if (!mounted) return;
    final next = _load();
    setState(() {
      _trash = next;
    });
  }

  MobileRuntimeClient? _currentClient() {
    final connection = ref.read(hostConnectionControllerProvider(widget.hostId));
    return connection is AsyncData && !connection.isLoading
        ? connection.value : null;
  }

  String _itemKey(MobileWorkspaceTrashEntry item) =>
      item.isNative ? 'native:${item.id}' : item.id;

  Future<void> _restore(_RecoverySnapshot snapshot, MobileWorkspaceTrashEntry item) async {
    if (_restoringId != null || !identical(_currentClient(), snapshot.client)) {
      return;
    }
    final client = snapshot.client;
    final crossVolume = item.isNative && client.supportsWorkspaceCrossVolumeTrash;
    if (item.copyBased && !crossVolume) return;
    final key = _itemKey(item);
    setState(() {
      _restoringId = key;
      _confirming = true;
    });
    var attempted = false;
    try {
      final accepted = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          scrollable: true,
          title: Text(item.isDirectory
              ? 'Restore this folder?'
              : item.isNative ? 'Restore this file?' : 'Restore this text file?'),
          content: Text(
            'Restore ${item.relativePath} to the original folder? An existing path will not be overwritten. The recovery item is retained if restoration is blocked.'
            '${crossVolume ? '\n\nCross-volume restoration verifies the copy before retiring the backup. Original ACLs, timestamps and filesystem metadata may differ.' : ''}'
            '${item.sourceCleanupPending ? '\n\nThe original cleanup may be incomplete. The Host will not discard unreviewed data.' : ''}',
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(context).pop(false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(context).pop(true),
              child: const Text('Restore'),
            ),
          ],
        ),
      );
      if (accepted != true || !mounted || !identical(_currentClient(), client) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      attempted = true;
      setState(() => _confirming = false);
      final restored = item.isNative
          ? await client.restoreWorkspaceNativeFromTrash(workspaceId: widget.workspaceId, item: item, allowCrossVolume: crossVolume)
          : await client.restoreWorkspaceTextFromTrash(workspaceId: widget.workspaceId, trashId: item.id);
      if (restored != item.relativePath) {
        throw StateError('Recovery receipt did not match the selected path.');
      }
      if (!mounted || !identical(_currentClient(), client)) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Restored ${item.relativePath}')),
      );
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Recovery path already occupied', error, trace);
      if (mounted && identical(_currentClient(), client)) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: Text('Restore blocked: a file already exists at this path.')),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Could not restore workspace item', error, trace);
      if (mounted && identical(_currentClient(), client)) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: Text('Restore not confirmed. Refresh and check the original path before retrying.')),
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _restoringId = null;
          _confirming = false;
        });
        if (attempted) _refresh();
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final provider = hostConnectionControllerProvider(widget.hostId);
    final connection = ref.watch(provider);
    ref.listen(provider, (previous, next) {
      if (next is AsyncData && !next.isLoading &&
          (previous?.isLoading != false || previous?.hasError == true ||
              !identical(previous?.value, next.value))) {
        _refresh();
      }
    });
    final client = connection is AsyncData && !connection.isLoading
        ? connection.value : null;
    return PopScope(
      canPop: _restoringId == null,
      child: Scaffold(
        appBar: AppBar(
          title: const Text('Recoverable files'),
          actions: <Widget>[
            IconButton(
              tooltip: 'Refresh recovered files',
              icon: const Icon(Icons.refresh),
              onPressed: _restoringId == null ? _refresh : null,
            ),
          ],
        ),
        body: SafeArea(
          child: FutureBuilder<_RecoverySnapshot>(
            future: _trash,
            builder: (context, snapshot) {
              if (snapshot.hasError) {
                return Center(
                  child: Padding(
                    padding: AleraTokens.contentPadding,
                    child: Text('Unable to list recovery files: ${snapshot.error}'),
                  ),
                );
              }
              final data = snapshot.data;
              if (data == null || snapshot.connectionState != ConnectionState.done ||
                  !identical(client, data.client)) {
                return const Center(child: CircularProgressIndicator());
              }
              return ListView(
                children: <Widget>[
                  Padding(
                    padding: AleraTokens.contentPadding,
                    child: Text(
                      'Stored on the paired host, outside the workspace. No automatic purge or permanent-delete control.'
                      '${data.native == null ? '' : '\nFiles and folders: limit ${data.native!.limit} items / ${data.native!.capacityBytes ~/ (1024 * 1024)} MiB.'}'
                      '${data.text == null ? '' : '\nText backups: limit ${data.text!.limit} files / ${data.text!.capacityBytes ~/ (1024 * 1024)} MiB.'}',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ),
                  for (final error in data.errors)
                    ListTile(leading: const Icon(Icons.error_outline), title: Text(error)),
                  if (data.items.isEmpty && data.errors.isEmpty)
                    const ListTile(
                      leading: Icon(Icons.delete_outline),
                      title: Text('No recoverable files'),
                    ),
                  for (final item in data.items)
                    ListTile(
                      key: ValueKey<String>(_itemKey(item)),
                      leading: Icon(item.isDirectory
                          ? Icons.folder_outlined : Icons.restore_from_trash_outlined),
                      title: Text(
                        item.relativePath,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                      subtitle: Text(
                        '${item.isDirectory ? '${item.entryCount} entries · ' : ''}${item.sizeBytes} bytes · ${DateTime.fromMillisecondsSinceEpoch(item.deletedAtMs).toLocal()}'
                        '${item.copyBased ? '\nCross-volume copy' : ''}'
                        '${item.sourceCleanupPending ? '\nCleanup may be incomplete. Inspect: ${item.quarantineRelativePath}' : ''}',
                        maxLines: item.sourceCleanupPending ? 6 : 3,
                      ),
                      trailing: _restoringId == _itemKey(item) && !_confirming
                          ? const SizedBox(
                              width: 28,
                              height: 28,
                              child: CircularProgressIndicator(),
                            )
                          : TextButton(
                              onPressed: _restoringId == null &&
                                  (!item.copyBased || data.client.supportsWorkspaceCrossVolumeTrash)
                                  ? () => _restore(data, item)
                                  : null,
                              child: const Text('Restore'),
                            ),
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}
