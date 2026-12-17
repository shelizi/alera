import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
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
  ]..sort((a, b) {
    final time = b.deletedAtMs.compareTo(a.deletedAtMs);
    if (time != 0) return time;
    return _recoveryKey(a).compareTo(_recoveryKey(b));
  });
}

const _maxRecoveryBatch = 50;

enum _RestoreOutcome { completed, blocked, uncertain, notAttempted }

String _recoveryKey(MobileWorkspaceTrashEntry item) =>
    item.isNative ? 'native:${item.id}' : item.id;

bool _sameRecoveryRecord(MobileWorkspaceTrashEntry a, MobileWorkspaceTrashEntry b) =>
    a.id == b.id && a.storage == b.storage &&
    a.relativePath == b.relativePath && a.sha256 == b.sha256 &&
    a.sizeBytes == b.sizeBytes && a.deletedAtMs == b.deletedAtMs &&
    a.isDirectory == b.isDirectory && a.entryCount == b.entryCount &&
    a.copyBased == b.copyBased && a.sourceCleanupPending == b.sourceCleanupPending &&
    a.quarantineRelativePath == b.quarantineRelativePath;

/// Never let separate backup versions or overlapping destination trees compete
/// within a single batch. Comparisons are case-insensitive on every Host.
bool _overlappingRecovery(MobileWorkspaceTrashEntry a, MobileWorkspaceTrashEntry b) {
  final x = a.relativePath.toLowerCase();
  final y = b.relativePath.toLowerCase();
  return x == y || x.startsWith('$y/') || y.startsWith('$x/');
}

bool _canRestoreRecovery(MobileRuntimeClient client, MobileWorkspaceTrashEntry item) =>
    item.isNative
        ? client.supportsWorkspaceNativeTrash &&
            (!item.copyBased || client.supportsWorkspaceCrossVolumeTrash)
        : item.storage == 'text' && client.supportsWorkspaceTextTrash;

bool _canBatchRestore(MobileRuntimeClient client, MobileWorkspaceTrashEntry item) =>
    _canRestoreRecovery(client, item) &&
    RegExp(r'^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$').hasMatch(item.id) &&
    RegExp(r'^[a-f0-9]{64}$').hasMatch(item.sha256) &&
    item.relativePath.split('/').every(isSafeMobileWorkspaceFileName) &&
    item.sizeBytes >= 0 && item.entryCount >= 0 &&
    (item.isNative || (!item.isDirectory && !item.copyBased && !item.sourceCleanupPending));

String _restoreOutcomeLabel(_RestoreOutcome outcome) => switch (outcome) {
  _RestoreOutcome.completed => 'Restored',
  _RestoreOutcome.blocked => 'Blocked',
  _RestoreOutcome.uncertain => 'Not confirmed',
  _RestoreOutcome.notAttempted => 'Not attempted',
};

class _WorkspaceTrashScreenState extends ConsumerState<WorkspaceTrashScreen> {
  static final Logger _logger = Logger('WorkspaceTrashScreen');
  late Future<_RecoverySnapshot> _trash;
  String? _restoringId;
  bool _confirming = false;
  bool _batchBusy = false;
  bool _selecting = false;
  final Set<String> _selected = {};
  bool get _busy => _restoringId != null || _batchBusy;

  @override
  void initState() {
    super.initState();
    _trash = _load();
  }

  Future<_RecoverySnapshot> _load({MobileRuntimeClient? source}) async {
    final client = source ?? await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    if (client == null) throw StateError('Host connection unavailable.');
    MobileWorkspaceTrashList? text;
    MobileWorkspaceTrashList? native;
    final errors = <String>[];
    // Keep legacy recovery available even if the native store has a problem.
    if (client.supportsWorkspaceTextTrash) {
      try {
        text = _checkedList(await client.listWorkspaceTextTrash(widget.workspaceId), native: false);
      } on Object catch (error, trace) {
        _logger.warning('Could not list text recovery', error, trace);
        errors.add('Unable to list text recovery files.');
      }
    }
    if (client.supportsWorkspaceNativeTrash) {
      try {
        native = _checkedList(await client.listWorkspaceNativeTrash(widget.workspaceId), native: true);
      } on Object catch (error, trace) {
        _logger.warning('Could not list native recovery', error, trace);
        errors.add('Unable to list native recovery items.');
      }
    }
    return _RecoverySnapshot(client, text, native, errors);
  }

  MobileWorkspaceTrashList _checkedList(MobileWorkspaceTrashList list, {required bool native}) {
    if (list.items.length > 64 ||
        list.items.any((item) => item.isNative != native) ||
        list.items.map(_recoveryKey).toSet().length != list.items.length) {
      throw const FormatException('Invalid recovery list.');
    }
    return MobileWorkspaceTrashList(
      items: List.unmodifiable(list.items),
      limit: list.limit, capacityBytes: list.capacityBytes,
    );
  }

  void _clearSelection() {
    _selecting = false;
    _selected.clear();
  }

  void _refresh() {
    if (!mounted) return;
    final next = _load();
    setState(() {
      _clearSelection();
      _trash = next;
    });
  }

  void _notice(String message,[Map<String,Object?> values=const {}]) {
    if (!mounted) return;
    ScaffoldMessenger.of(context)
      ..clearSnackBars()
      ..showSnackBar(SnackBar(content: MobileText(message, values:values)));
  }

  bool _scopeCurrent(_RecoverySnapshot snapshot, Future<_RecoverySnapshot> original) =>
      mounted && identical(_trash, original) &&
      identical(_currentClient(), snapshot.client) &&
      ModalRoute.of(context)?.isCurrent == true;

  List<MobileWorkspaceTrashEntry> _chosen(_RecoverySnapshot snapshot) =>
      snapshot.items.where((item) => _selected.contains(_recoveryKey(item))).toList();

  void _beginSelection(_RecoverySnapshot snapshot, [MobileWorkspaceTrashEntry? item]) {
    if (_busy || !identical(_currentClient(), snapshot.client)) return;
    setState(() {
      _selecting = true;
      _selected.clear();
      if (item != null && _canBatchRestore(snapshot.client, item)) {
        _selected.add(_recoveryKey(item));
      }
    });
  }

  void _exitSelection() {
    if (_busy) return;
    setState(_clearSelection);
  }

  void _toggleSelection(_RecoverySnapshot snapshot, MobileWorkspaceTrashEntry item) {
    if (_busy || !_selecting || !identical(_currentClient(), snapshot.client) ||
        !_canBatchRestore(snapshot.client, item)) {
      return;
    }
    final key = _recoveryKey(item);
    if (_selected.contains(key)) {
      setState(() => _selected.remove(key));
      return;
    }
    if (_selected.length >= _maxRecoveryBatch) {
      _notice('Select at most {limit} recovery items.',{'limit':_maxRecoveryBatch});
      return;
    }
    if (_chosen(snapshot).any((other) => _overlappingRecovery(other, item))) {
      _notice('Select only one backup for each path. Restore overlapping folders and files separately.');
      return;
    }
    setState(() => _selected.add(key));
  }

  void _selectRestorable(_RecoverySnapshot snapshot) {
    if (_busy || !_selecting || !identical(_currentClient(), snapshot.client)) return;
    final available = snapshot.items.where((item) => _canBatchRestore(snapshot.client, item)).toList();
    final selected = _chosen(snapshot);
    if (_selected.length == _maxRecoveryBatch ||
        available.every((item) => _selected.contains(_recoveryKey(item)) ||
            selected.any((other) => _overlappingRecovery(other, item)))) {
      setState(() => _selected.clear());
      return;
    }
    setState(() {
      for (final item in available) {
        if (selected.length >= _maxRecoveryBatch) break;
        if (selected.any((other) => _overlappingRecovery(other, item))) continue;
        selected.add(item);
        _selected.add(_recoveryKey(item));
      }
    });
    if (selected.length < available.length) {
      _notice('Selected {count} of {total} restorable items. Overlapping paths and the {limit}-item limit are respected.',{'count':selected.length,'total':available.length,'limit':_maxRecoveryBatch});
    }
  }

  Future<void> _restoreItem(MobileRuntimeClient client, MobileWorkspaceTrashEntry item, {required bool crossVolume}) async {
    final restored = item.isNative
        ? await client.restoreWorkspaceNativeFromTrash(
            workspaceId: widget.workspaceId, item: item, allowCrossVolume: crossVolume)
        : await client.restoreWorkspaceTextFromTrash(
            workspaceId: widget.workspaceId, trashId: item.id);
    if (restored != item.relativePath) {
      throw StateError('Recovery receipt did not match the selected path.');
    }
  }

  Future<void> _restoreBatch(_RecoverySnapshot snapshot) async {
    final original = _trash;
    final selected = _chosen(snapshot);
    final client = snapshot.client;
    final crossVolume = client.supportsWorkspaceCrossVolumeTrash;
    bool current() => _scopeCurrent(snapshot, original) && _selecting &&
        selected.length == _selected.length &&
        selected.every((item) => _selected.contains(_recoveryKey(item)) &&
            _canBatchRestore(client, item)) &&
        client.supportsWorkspaceCrossVolumeTrash == crossVolume;
    if (_busy || selected.isEmpty || selected.length > _maxRecoveryBatch || !current()) return;
    for (var i = 0; i < selected.length; i++) {
      if (selected.skip(i + 1).any((other) => _overlappingRecovery(selected[i], other))) {
        _notice('Restore overlapping paths separately.');
        return;
      }
    }
    final outcomes = List.filled(selected.length, _RestoreOutcome.notAttempted);
    var approved = false;
    var attempted = false;
    var refresh = false;
    setState(() {
      _batchBusy = true;
      _confirming = true;
    });
    try {
      final accepted = await showDialog<bool>(
        context: context,
        builder: (dialog) => AlertDialog(
          title: MobileText('Restore {count} items?',values:{'count':selected.length}),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const MobileText('Restore each item to its original path. Existing files will not be overwritten. The Host checks each backup before restoration.'),
              const SizedBox(height: 8),
              const MobileText('If a request fails, the remaining items will not be attempted. Completed restores are not rolled back.'),
              if (crossVolume && selected.any((item) => item.isNative)) ...[
                const SizedBox(height: 8),
                const MobileText('Cross-volume restoration verifies file contents before retiring the backup. ACLs, timestamps and filesystem metadata may differ.'),
              ],
              for (final item in selected) ...[
                const Divider(),
                SelectableText('/${item.relativePath}'),
                Text(_itemDetails(dialog,item), style: Theme.of(dialog).textTheme.bodySmall),
                MobileText(item.isNative ? 'Native recovery' : 'Text backup'),
              ],
            ],
          ),
          actions: [
            TextButton(onPressed: () => Navigator.of(dialog).pop(false), child: const MobileText('Cancel')),
            FilledButton(onPressed: () => Navigator.of(dialog).pop(true), child: const MobileText('Restore')),
          ],
        ),
      );
      if (accepted != true || !mounted || !current()) return;
      approved = true;
      setState(() => _confirming = false);
      // The list used for the dialog can become stale while the user reviews
      // it. Re-read on the pinned connection and compare every chosen record
      // before issuing the first mutation, including legacy text records.
      final fresh = await _load(source: client);
      if (!current()) return;
      final available = {for (final item in fresh.items) _recoveryKey(item): item};
      if (selected.any((item) {
        final record = available[_recoveryKey(item)];
        return record == null || !_sameRecoveryRecord(item, record);
      })) {
        refresh = true;
        _notice('Recovery list changed. No items restored. Review the refreshed list.');
        return;
      }
      for (var i = 0; i < selected.length; i++) {
        if (!current()) break;
        final item = selected[i];
        attempted = true;
        try {
          await _restoreItem(client, item, crossVolume: item.isNative && crossVolume);
          outcomes[i] = _RestoreOutcome.completed;
        } on MobileRuntimeConflictException catch (error, trace) {
          outcomes[i] = _RestoreOutcome.blocked;
          _logger.warning('Batch restore blocked: ${item.relativePath}', error, trace);
          break;
        } on Object catch (error, trace) {
          outcomes[i] = _RestoreOutcome.uncertain;
          _logger.warning('Batch restore not confirmed: ${item.relativePath}', error, trace);
          break;
        }
      }
    } on Object catch (error, trace) {
      _logger.warning('Batch restore review unavailable', error, trace);
      if (current()) {
        refresh = true;
        _notice('Cannot verify the recovery list. No items restored.');
      }
    } finally {
      if (mounted) {
        setState(() {
          _batchBusy = false;
          _confirming = false;
          if (approved) _clearSelection();
        });
        if ((attempted || refresh) && identical(client, _currentClient())) {
          _refresh();
        }
      }
    }
    if (!approved || !mounted || ModalRoute.of(context)?.isCurrent != true) return;
    final completed = outcomes.where((value) => value == _RestoreOutcome.completed).length;
    final unattempted = outcomes.where((value) => value == _RestoreOutcome.notAttempted).length;
    await showDialog<void>(
      context: context,
      builder: (dialog) => AlertDialog(
        title: const MobileText('Restore results'),
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            MobileText('{count} of {total} restored',values:{'count':completed,'total':selected.length}),
            if (outcomes.contains(_RestoreOutcome.blocked))
              const MobileText('A restore was blocked. Its backup was retained.'),
            if (outcomes.contains(_RestoreOutcome.uncertain))
              const MobileText('1 not confirmed. Refresh and check the original path before trying again.'),
            if(unattempted>0)MobileText('{count} not attempted',values:{'count':unattempted}),
            for (var i = 0; i < selected.length; i++)
              ListTile(
                dense: true,
                contentPadding: EdgeInsets.zero,
                leading: Icon(switch (outcomes[i]) {
                  _RestoreOutcome.completed => Icons.check_circle_outline,
                  _RestoreOutcome.blocked || _RestoreOutcome.uncertain => Icons.warning_amber_outlined,
                  _RestoreOutcome.notAttempted => Icons.remove_circle_outline,
                }),
                title: Text('/${selected[i].relativePath}'),
                subtitle: MobileText(_restoreOutcomeLabel(outcomes[i])),
              ),
          ],
        ),
        actions: [
          TextButton(onPressed: () => Navigator.of(dialog).pop(), child: const MobileText('Done')),
        ],
      ),
    );
  }

  String _itemDetails(BuildContext context,MobileWorkspaceTrashEntry item) => [
      '${item.isDirectory ? "${mobileText(context,'{count} entries',{'count':item.entryCount})} · " : ""}${mobileText(context,'{count} bytes',{'count':item.sizeBytes})} · ${DateTime.fromMillisecondsSinceEpoch(item.deletedAtMs).toLocal()}',
      if(item.copyBased) mobileText(context,'Cross-volume copy'),
      if(item.sourceCleanupPending)mobileText(context,'Cleanup may be incomplete. Inspect: {path}',{'path':item.quarantineRelativePath}),].join('\n');


  MobileRuntimeClient? _currentClient() {
    final connection = ref.read(hostConnectionControllerProvider(widget.hostId));
    return connection is AsyncData && !connection.isLoading
        ? connection.value : null;
  }

  Future<void> _restore(_RecoverySnapshot snapshot, MobileWorkspaceTrashEntry item) async {
    final original = _trash;
    if (_busy || _selecting || !_scopeCurrent(snapshot, original) ||
        !_canRestoreRecovery(snapshot.client, item)) {
      return;
    }
    final client = snapshot.client;
    final crossVolume = item.isNative && client.supportsWorkspaceCrossVolumeTrash;
    final key = _recoveryKey(item);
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
          title: MobileText(item.isDirectory
              ? 'Restore this folder?'
              : item.isNative ? 'Restore this file?' : 'Restore this text file?'),
          content: Text(
            [mobileText(context,'Restore {path} to the original folder? An existing path will not be overwritten. The recovery item is retained if restoration is blocked.',{'path':item.relativePath}),
            if(crossVolume) mobileText(context,'Cross-volume restoration verifies the copy before retiring the backup. Original ACLs, timestamps and filesystem metadata may differ.'),
            if(item.sourceCleanupPending)mobileText(context,'The original cleanup may be incomplete. The Host will not discard unreviewed data.')].join('\n\n'),
          ),
          actions: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(context).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(context).pop(true),
              child: const MobileText('Restore'),
            ),
          ],
        ),
      );
      if (accepted != true || !mounted || !_scopeCurrent(snapshot, original) ||
          !_canRestoreRecovery(client, item) ||
          (item.isNative && client.supportsWorkspaceCrossVolumeTrash != crossVolume)) {
        return;
      }
      attempted = true;
      setState(() => _confirming = false);
      await _restoreItem(client, item, crossVolume: crossVolume);
      if (!mounted || !identical(_currentClient(), client)) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: MobileText('Restored {path}',values:{'path':item.relativePath})),
      );
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Recovery path already occupied', error, trace);
      if (mounted && identical(_currentClient(), client)) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Restore blocked: a file already exists at this path.')),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning('Could not restore workspace item', error, trace);
      if (mounted && identical(_currentClient(), client)) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Restore not confirmed. Refresh and check the original path before retrying.')),
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _restoringId = null;
          _confirming = false;
        });
        if (attempted && identical(_currentClient(), client)) _refresh();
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
      } else if (next.isLoading || next.hasError) {
        if (_selecting) setState(_clearSelection);
      }
    });
    final client = connection is AsyncData && !connection.isLoading
        ? connection.value : null;
    return FutureBuilder<_RecoverySnapshot>(
      future: _trash,
      builder: (context, snapshot) {
        final data = snapshot.connectionState == ConnectionState.done &&
                !snapshot.hasError && identical(client, snapshot.data?.client)
            ? snapshot.data : null;
        final items = data?.items ?? <MobileWorkspaceTrashEntry>[];
        final canSelect = data != null && !_busy &&
            items.any((item) => _canBatchRestore(data.client, item));
        final selected = data == null ? <MobileWorkspaceTrashEntry>[] : _chosen(data);
        return PopScope(
          canPop: !_busy && !_selecting,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop && !_busy && _selecting) _exitSelection();
          },
          child: Scaffold(
            appBar: AppBar(
              title: MobileText(_selecting ? '{count} selected' : 'Recoverable files',values:{'count':_selected.length}),
              leading: _selecting
                  ? IconButton(
                      tooltip: mobileText(context,'Exit recovery selection'),
                      icon: const Icon(Icons.close),
                      onPressed: _busy ? null : _exitSelection,
                    )
                  : null,
              actions: [
                if (_selecting)
                  IconButton(
                    tooltip: mobileText(context,'Select restorable items'),
                    icon: const Icon(Icons.select_all),
                    onPressed: canSelect ? () => _selectRestorable(data) : null,
                  )
                else ...[
                  IconButton(
                    tooltip: mobileText(context,'Select recovery items'),
                    icon: const Icon(Icons.checklist),
                    onPressed: canSelect ? () => _beginSelection(data) : null,
                  ),
                  IconButton(
                    tooltip: mobileText(context,'Refresh recovered files'),
                    icon: const Icon(Icons.refresh),
                    onPressed: _busy ? null : _refresh,
                  ),
                ],
              ],
            ),
            body: SafeArea(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (_batchBusy && !_confirming)
                    const LinearProgressIndicator(minHeight: AleraTokens.strokeSm),
                  Expanded(
                    child: snapshot.hasError || connection.hasError
                        ? Center(
                            child: Padding(
                              padding: AleraTokens.contentPadding,
                              child: MobileText('Unable to list recovery files: {error}',values:{'error':snapshot.error??connection.error}),
                            ),
                          )
                        : data == null
                        ? const Center(child: CircularProgressIndicator())
                        : ListView(
                            children: [
                              Padding(
                                padding: AleraTokens.contentPadding,
                                child: Text(
                                  [mobileText(context,'Stored on the paired host, outside the workspace. No automatic purge or permanent-delete control.'),
                                  if(data.native!=null)mobileText(context,'Files and folders: limit {limit} items / {size} MiB.',{'limit':data.native!.limit,'size':data.native!.capacityBytes~/(1024*1024)}),
                                  if(data.text!=null)mobileText(context,'Text backups: limit {limit} files / {size} MiB.',{'limit':data.text!.limit,'size':data.text!.capacityBytes~/(1024*1024)})].join('\n'),
                                  style: Theme.of(context).textTheme.bodySmall,
                                ),
                              ),
                              for (final error in data.errors)
                                ListTile(leading: const Icon(Icons.error_outline), title: MobileText(error)),
                              if (items.isEmpty && data.errors.isEmpty)
                                const ListTile(
                                  leading: Icon(Icons.delete_outline),
                                  title: MobileText('No recoverable files'),
                                ),
                              for (final item in items)
                                ListTile(
                                  key: ValueKey<String>(_recoveryKey(item)),
                                  selected: _selecting && _selected.contains(_recoveryKey(item)),
                                  leading: _selecting
                                      ? Checkbox(
                                          value: _selected.contains(_recoveryKey(item)),
                                          semanticLabel: mobileText(context,'Select {path}',{'path':item.relativePath}),
                                          onChanged: !_busy && _canBatchRestore(data.client, item)
                                              ? (_) => _toggleSelection(data, item) : null,
                                        )
                                      : Icon(item.isDirectory ? Icons.folder_outlined : Icons.restore_from_trash_outlined),
                                  title: Text(
                                    item.relativePath, maxLines: 2, overflow: TextOverflow.ellipsis,
                                  ),
                                  subtitle: Text(_itemDetails(context,item), maxLines: item.sourceCleanupPending ? 6 : 3),
                                  onTap: _selecting && !_busy && _canBatchRestore(data.client, item)
                                      ? () => _toggleSelection(data, item) : null,
                                  onLongPress: !_busy && _canBatchRestore(data.client, item)
                                      ? () => _selecting ? _toggleSelection(data, item) : _beginSelection(data, item)
                                      : null,
                                  trailing: _selecting
                                      ? Icon(item.isDirectory ? Icons.folder_outlined : Icons.restore_from_trash_outlined)
                                      : _restoringId == _recoveryKey(item) && !_confirming
                                      ? const SizedBox(width: 28, height: 28, child: CircularProgressIndicator())
                                      : TextButton(
                                          onPressed: !_busy && _canRestoreRecovery(data.client, item)
                                              ? () => _restore(data, item) : null,
                                          child: const MobileText('Restore'),
                                        ),
                                ),
                            ],
                          ),
                  ),
                ],
              ),
            ),
            bottomNavigationBar: _selecting
                ? SafeArea(
                    top: false,
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          MobileText('{count} selected · max {limit}',values:{'count':_selected.length,'limit':_maxRecoveryBatch},
                              key: const ValueKey('recovery-selection-count')),
                          FilledButton.icon(
                            key: const ValueKey('recovery-batch-restore'),
                            onPressed: !_busy && data != null && selected.isNotEmpty &&
                                selected.length == _selected.length
                                ? () => _restoreBatch(data) : null,
                            icon: const Icon(Icons.restore_from_trash_outlined),
                            label: const MobileText('Restore selected'),
                          ),
                        ],
                      ),
                    ),
                  )
                : null,
          ),
        );
      },
    );
  }
}
