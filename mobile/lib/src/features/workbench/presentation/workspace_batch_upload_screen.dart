import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_batch_upload.dart';
import 'package:alera_mobile/src/features/workbench/infra/prompt_file_picker.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_current_scope_guard.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Keep the destination fixed while reviewing and transferring selected local
/// files. The batch is not atomic: confirmed files stay on the Host even when a
/// later file fails. A potentially committed file always ends this route's
/// ability to initiate another mutation.
class WorkspaceBatchUploadScreen extends ConsumerStatefulWidget {
  const WorkspaceBatchUploadScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.directory,
    required this.client,
    required this.files,
    required this.isCurrent,
    required this.onCommitAttempted,
  });

  final String hostId;
  final String workspaceId;
  final String directory;
  final MobileRuntimeClient client;
  final List<PromptFile> files;
  final bool Function() isCurrent;
  final VoidCallback onCommitAttempted;

  @override
  ConsumerState<WorkspaceBatchUploadScreen> createState() =>
      _WorkspaceBatchUploadScreenState();
}

class _Row {
  _Row(this.candidate);
  WorkspaceUploadCandidate candidate;
  bool included = true;
  WorkspaceBatchReviewRow? review;
  WorkspaceBatchUploadUpdate? upload;
  bool get confirmed => upload?.status == WorkspaceBatchUploadStatus.confirmed;
}

class _WorkspaceBatchUploadScreenState
    extends ConsumerState<WorkspaceBatchUploadScreen>
    with MobileCurrentScopeGuard<WorkspaceBatchUploadScreen> {
  late final List<_Row> _rows;
  bool _reviewing = false;
  bool _running = false;
  bool _stop = false;
  bool _uncertain = false;
  bool _publishing = false;
  bool _finished = false;
  String? _activeName;
  String? _notice;
  WorkspaceBatchUploadResult? _lastResult;
  int _runTotal = 0;
  int _runCount = 0;
  int _runConfirmed = 0;
  int _runConfirmedBytes = 0;
  int _activeBytes = 0;

  bool get _current => mounted && !currentScopeRetired && widget.isCurrent();
  bool get _busy => _reviewing || _running;
  bool get _editable => _current && !_busy && !_uncertain && !_finished;
  List<_Row> get _pending =>
      _rows.where((row) => row.included && !row.confirmed).toList();
  List<WorkspaceUploadCandidate> get _candidates =>
      _pending.map((row) => row.candidate).toList();
  List<ReviewedWorkspaceUpload>? get _reviewed {
    final pending = _pending;
    if (pending.isEmpty || pending.any((row) => row.review?.review == null)) {
      return null;
    }
    return pending.map((row) => row.review!.review!).toList(growable: false);
  }

  @override
  void initState() {
    super.initState();
    _rows = [
      for (var i = 0; i < widget.files.length; i++)
        _Row(
          WorkspaceUploadCandidate(
            id: i,
            source: widget.files[i],
            name: widget.files[i].name,
          ),
        ),
    ];
    watchCurrentScope(
      isCurrent: () => widget.isCurrent(),
      onScopeLost: _retireScope,
    );
  }

  void _checkScope() => checkCurrentScope();

  void _retireScope() {
    setState(() {
      _stop = true;
      if (_publishing) _uncertain = true;
      _notice = _uncertain
          ? 'Upload result is unconfirmed. Refresh the original Host folder.'
          : 'Host or folder changed. No further files will be uploaded.';
    });
  }

  @override
  void dispose() {
    _stop = true;
    super.dispose();
  }

  void _invalidateReview() {
    for (final row in _rows) {
      row.review = null;
    }
    _lastResult = null;
    _notice = null;
  }

  Future<void> _rename(_Row row) async {
    if (!_editable || row.confirmed) return;
    var draft = row.candidate.name;
    final name = await showDialog<String>(
      context: context,
      builder: (context) => AlertDialog(
        scrollable: true,
        title: const MobileText('Destination filename'),
        content: TextFormField(
          key: const ValueKey('batch-upload-name-editor'),
          initialValue: draft,
          autofocus: true,
          decoration: InputDecoration(
            labelText: mobileText(context, 'Name on Host'),
          ),
          onChanged: (value) => draft = value,
          onFieldSubmitted: (value) => Navigator.of(context).pop(value),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(draft),
            child: const MobileText('Apply'),
          ),
        ],
      ),
    );
    if (name == null ||
        !_editable ||
        row.confirmed ||
        row.candidate.name == name) {
      return;
    }
    setState(() {
      row.candidate = row.candidate.renamed(name);
      _invalidateReview();
    });
  }

  void _include(_Row row, bool value) {
    if (!_editable || row.confirmed) return;
    setState(() {
      row.included = value;
      _invalidateReview();
    });
  }

  Future<void> _reviewBatch() async {
    final candidates = _candidates;
    if (!_editable ||
        !canReviewWorkspaceUploadBatch(widget.directory, candidates)) {
      return;
    }
    setState(() {
      _reviewing = true;
      _invalidateReview();
      for (final row in _pending) {
        row.upload = null;
      }
    });
    try {
      final reviewed = await reviewWorkspaceUploadBatch(
        workspaceId: widget.workspaceId,
        directory: widget.directory,
        candidates: candidates,
        review: widget.client.reviewWorkspaceUpload,
        isCurrent: () => _current,
        onRow: (result) {
          if (_current) {
            setState(() => _rows[result.candidate.id].review = result);
          }
        },
      );
      if (_current) {
        setState(() {
          final ready = reviewed
              .where((row) => row.status == WorkspaceBatchReviewStatus.ready)
              .length;
          _notice = ready == reviewed.length
              ? 'All selected destinations reviewed. Confirm to start transferring files.'
              : 'Some destinations need attention. Rename or exclude those files, then review again.';
        });
      }
    } on WorkspaceUploadCancelled {
      // Retired routes may never start transfer.
    } on Object {
      if (_current) {
        setState(
          () => _notice = 'Destination review stopped. No file data was sent during this review.',
        );
      }
    } finally {
      if (mounted) setState(() => _reviewing = false);
    }
  }

  Future<void> _run() async {
    final reviewed = _reviewed;
    if (!_editable ||
        reviewed == null ||
        !canReviewWorkspaceUploadBatch(widget.directory, _candidates)) {
      return;
    }
    setState(() {
      _running = true;
      _stop = false;
      _publishing = false;
      _runTotal = workspaceBatchUploadBytes(_candidates);
      _runCount = reviewed.length;
      _runConfirmed = 0;
      _runConfirmedBytes = 0;
      _activeBytes = 0;
      _activeName = null;
      _lastResult = null;
      _notice = null;
    });
    try {
      final result = await runWorkspaceUploadBatch(
        workspaceId: widget.workspaceId,
        directory: widget.directory,
        reviewed: reviewed,
        upload: widget.client.uploadWorkspaceFile,
        isCurrent: () => _current,
        shouldStop: () => _stop,
        onCommitAttempted: widget.onCommitAttempted,
        onUpdate: (update) {
          if (!mounted) return;
          setState(() {
            _rows[update.candidate.id].upload = update;
            _activeName = update.candidate.name;
            _activeBytes = update.acknowledgedBytes;
            _publishing =
                update.status == WorkspaceBatchUploadStatus.publishing;
            if (update.status == WorkspaceBatchUploadStatus.confirmed) {
              _runConfirmed++;
              _runConfirmedBytes += update.candidate.source.sizeBytes;
              _activeBytes = 0;
            }
            if (update.status == WorkspaceBatchUploadStatus.unconfirmed) {
              _uncertain = true;
            }
          });
        },
      );
      if (mounted) {
        setState(() {
          _lastResult = result;
          _uncertain =
              _uncertain ||
              result.reason == WorkspaceBatchStopReason.unconfirmed;
          _finished = result.reason == WorkspaceBatchStopReason.completed;
          _notice = switch (result.reason) {
            WorkspaceBatchStopReason.completed =>
              'All included files were confirmed by the Host.',
            WorkspaceBatchStopReason.cancelled => 'Batch stopped. Confirmed files are kept; remaining files can be reviewed again.',
            WorkspaceBatchStopReason.scopeChanged => 'Host or folder changed. Confirmed files are kept on the original Host.',
            WorkspaceBatchStopReason.failed => 'Batch stopped before publication of the failed file. Review remaining files before retrying.',
            WorkspaceBatchStopReason.unconfirmed => 'A file may have been created. Return to Explorer and refresh before retrying; remaining files were not sent.',
          };
          // A failed or cancelled batch never reuses destination review tokens.
          for (final row in _rows) {
            row.review = null;
          }
        });
      }
    } on Object {
      if (mounted) {
        setState(() {
          // Unexpected control-flow failures may have followed a publication.
          _uncertain = true;
          _notice = 'Batch result is unconfirmed. Refresh the Host folder before retrying.';
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _running = false;
          _publishing = false;
        });
      }
    }
  }

  String _size(int bytes) => bytes < 0
      ? mobileText(context, 'Unavailable')
      : bytes < 1024
      ? '$bytes B'
      : bytes < 1024 * 1024
      ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
      : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';

  String _status(_Row row, String? issue) {
    if (row.confirmed) return mobileText(context, 'Confirmed on Host');
    if (!row.included) return mobileText(context, 'Excluded');
    if (issue != null) return mobileText(context, issue);
    final upload = row.upload;
    if (upload != null) {
      return switch (upload.status) {
        WorkspaceBatchUploadStatus.uploading => mobileText(
          context,
          'Uploading {size}',
          {'size': _size(upload.acknowledgedBytes)},
        ),
        WorkspaceBatchUploadStatus.publishing => mobileText(
          context,
          'Verifying and publishing',
        ),
        WorkspaceBatchUploadStatus.confirmed => mobileText(
          context,
          'Confirmed on Host',
        ),
        WorkspaceBatchUploadStatus.cancelled => mobileText(
          context,
          'Cancelled before publication',
        ),
        WorkspaceBatchUploadStatus.failed => mobileText(
          context,
          'Failed before publication',
        ),
        WorkspaceBatchUploadStatus.unconfirmed => mobileText(
          context,
          'Unconfirmed — check Host folder',
        ),
      };
    }
    return switch (row.review?.status) {
      WorkspaceBatchReviewStatus.ready => mobileText(
        context,
        'Destination ready',
      ),
      WorkspaceBatchReviewStatus.conflict => mobileText(
        context,
        'Name already exists on Host',
      ),
      WorkspaceBatchReviewStatus.failed => mobileText(
        context,
        'Destination review failed',
      ),
      WorkspaceBatchReviewStatus.notReviewed => mobileText(
        context,
        'Not reviewed',
      ),
      null =>
        _lastResult != null
            ? mobileText(context, 'Not started')
            : mobileText(context, 'Needs destination review'),
    };
  }

  Widget _fileRow(_Row row, String? issue) {
    final status = _status(row, issue);
    final warning =
        issue != null ||
        row.review?.status == WorkspaceBatchReviewStatus.conflict ||
        row.review?.status == WorkspaceBatchReviewStatus.failed ||
        row.upload?.status == WorkspaceBatchUploadStatus.unconfirmed ||
        row.upload?.status == WorkspaceBatchUploadStatus.failed;
    return Card(
      margin: const EdgeInsets.only(bottom: 6),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 8),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.center,
          children: [
            if (row.confirmed)
              const SizedBox(width: 48, child: Icon(Icons.check_circle_outline))
            else
              Checkbox(
                key: ValueKey('batch-upload-include-${row.candidate.id}'),
                semanticLabel: mobileText(context, 'Include {name}', {
                  'name': row.candidate.source.name,
                }),
                value: row.included,
                onChanged: _editable
                    ? (value) => _include(row, value ?? false)
                    : null,
              ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    row.candidate.name,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontWeight: FontWeight.w600),
                  ),
                  if (row.candidate.name != row.candidate.source.name)
                    Text(
                      mobileText(context, 'From {name}', {
                        'name': row.candidate.source.name,
                      }),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                  Text(_size(row.candidate.source.sizeBytes)),
                  Text(
                    status,
                    style: warning
                        ? TextStyle(color: Theme.of(context).colorScheme.error)
                        : null,
                  ),
                ],
              ),
            ),
            IconButton(
              key: ValueKey('batch-upload-rename-${row.candidate.id}'),
              tooltip: mobileText(context, 'Rename {name}', {
                'name': row.candidate.name,
              }),
              onPressed: _editable && row.included && !row.confirmed
                  ? () => _rename(row)
                  : null,
              icon: const Icon(Icons.edit_outlined),
            ),
          ],
        ),
      ),
    );
  }

  Widget _progress() {
    final ratio = _runTotal > 0
        ? ((_runConfirmedBytes + _activeBytes) / _runTotal).clamp(0.0, 1.0)
        : (_runCount == 0 ? 0.0 : _runConfirmed / _runCount);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        LinearProgressIndicator(value: ratio),
        const SizedBox(height: 6),
        Text(
          mobileText(
            context,
            '{confirmed} / {count} confirmed · {sent} / {total} transferred',
            {
              'confirmed': _runConfirmed,
              'count': _runCount,
              'sent': _size(_runConfirmedBytes + _activeBytes),
              'total': _size(_runTotal),
            },
          ),
        ),
        if (_activeName != null)
          Text(
            mobileText(
              context,
              _publishing ? 'Publishing {name}' : 'Current: {name}',
              {'name': _activeName},
            ),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
          ),
        OutlinedButton(
          onPressed: _stop ? null : () => setState(() => _stop = true),
          child: Text(
            _stop
                ? mobileText(context, 'Stopping…')
                : _publishing
                ? mobileText(context, 'Stop after current file')
                : mobileText(context, 'Cancel batch'),
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(
      hostConnectionControllerProvider(widget.hostId),
      (_, _) => _checkScope(),
    );
    final candidates = _candidates;
    final issues = validateWorkspaceUploadCandidates(
      widget.directory,
      candidates,
    );
    final bytes = workspaceBatchUploadBytes(candidates);
    final allowed = canReviewWorkspaceUploadBatch(widget.directory, candidates);
    final reviewed = _reviewed;
    final confirmed = _rows.where((row) => row.confirmed).length;
    return PopScope(
      canPop: !_running,
      child: Scaffold(
        appBar: AppBar(title: const MobileText('Batch upload')),
        body: SafeArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(
                child: ListView(
                  padding: const EdgeInsets.all(12),
                  children: [
                    const MobileText('Destination folder'),
                    SelectableText('/${widget.directory}'),
                    const SizedBox(height: 8),
                    Text(
                      mobileText(context, '{count} pending · {size}', {
                        'count': candidates.length,
                        'size': _size(bytes),
                      }),
                    ),
                    const MobileText(
                      'Up to 50 files, 64 MiB each, 256 MiB per batch. Existing files are never replaced.',
                    ),
                    if (bytes > maxMobileWorkspaceBatchUploadBytes)
                      Text(
                        mobileText(
                          context,
                          'Batch exceeds 256 MiB. Exclude some files.',
                        ),
                        style: TextStyle(
                          color: Theme.of(context).colorScheme.error,
                        ),
                      ),
                    const SizedBox(height: 8),
                    if (_reviewing) const LinearProgressIndicator(),
                    if (_notice != null)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 8),
                        child: MobileText(_notice!),
                      ),
                    for (final row in _rows)
                      _fileRow(row, issues[row.candidate.id]),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (!_running && confirmed > 0)
                      Text(
                        mobileText(context, '{count} confirmed on Host', {
                          'count': confirmed,
                        }),
                      ),
                    if (!_running && _uncertain)
                      Text(
                        mobileText(
                          context,
                          'Check Host folder before retrying',
                        ),
                        style: TextStyle(
                          color: Theme.of(context).colorScheme.error,
                        ),
                      ),
                    _running
                        ? _progress()
                        : _finished ||
                              _uncertain ||
                              currentScopeRetired ||
                              (confirmed > 0 && candidates.isEmpty)
                        ? FilledButton(
                            onPressed: () => Navigator.of(context).pop(),
                            child: const MobileText('Done'),
                          )
                        : reviewed != null
                        ? FilledButton.icon(
                            key: const ValueKey('batch-upload-confirm'),
                            onPressed: _editable && allowed ? _run : null,
                            icon: const Icon(Icons.upload),
                            label: Text(
                              mobileText(context, 'Upload {count} files', {
                                'count': reviewed.length,
                              }),
                            ),
                          )
                        : FilledButton.icon(
                            key: const ValueKey('batch-upload-review'),
                            onPressed: _editable && allowed
                                ? _reviewBatch
                                : null,
                            icon: const Icon(Icons.fact_check_outlined),
                            label: Text(
                              confirmed == 0
                                  ? mobileText(context, 'Review destinations')
                                  : mobileText(
                                      context,
                                      'Review remaining files',
                                    ),
                            ),
                          ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
