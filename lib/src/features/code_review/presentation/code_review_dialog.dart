import 'dart:async';

import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_errors.dart';
import 'package:alera/src/features/code_review/application/code_review_service.dart';
import 'package:alera/src/features/code_review/domain/code_review_models.dart';
import 'package:alera/src/features/reading_diff/domain/reading_diff_models.dart';
import 'package:flutter/material.dart';

class CodeReviewDialog extends StatefulWidget {
  const CodeReviewDialog({
    super.key,
    required this.service,
    required this.request,
  });

  final CodeReviewService service;
  final ReadingDiffRequest request;

  @override
  State<CodeReviewDialog> createState() => _CodeReviewDialogState();
}

class _CodeReviewDialogState extends State<CodeReviewDialog> {
  CodeReviewPreparation? _preparation;
  CodeReviewResult? _result;
  String? _error;
  String? _runId;
  int _completed = 0;
  bool _preparing = true;
  bool _cached = false;
  bool _canceling = false;
  CodeReviewSeverity? _severity;

  bool get _running => _runId != null;

  @override
  void initState() {
    super.initState();
    unawaited(_prepare());
  }

  Future<void> _prepare() async {
    if (_running) return;
    _preparation?.dispose();
    setState(() {
      _preparing = true;
      _error = null;
      _preparation = null;
      _result = null;
      _cached = false;
    });
    try {
      final preparation = await widget.service.prepare(widget.request);
      if (!mounted) {
        preparation.dispose();
        return;
      }
      final cached = widget.service.cached(preparation);
      setState(() {
        _preparation = preparation;
        _result = cached;
        _cached = cached != null;
      });
    } catch (error) {
      if (mounted) setState(() => _error = _message(error));
    } finally {
      if (mounted) setState(() => _preparing = false);
    }
  }

  Future<void> _generate({required bool regenerate}) async {
    final preparation = _preparation;
    if (preparation == null || _running || _preparing) return;
    final runId = widget.service.newRunId();
    setState(() {
      _runId = runId;
      _completed = 0;
      _error = null;
      _result = null;
      _cached = false;
      _canceling = false;
      _severity = null;
    });
    try {
      final result = await widget.service.generate(
        preparation,
        runId: runId,
        regenerate: regenerate,
        onProgress: (completed, total) {
          if (mounted && _runId == runId) {
            setState(() => _completed = completed);
          }
        },
      );
      if (mounted && _runId == runId && !_canceling) {
        setState(() => _result = result);
      }
    } on AiAssistCanceledException {
      if (mounted && _runId == runId) {
        setState(() => _error = 'Code Review canceled.');
      }
    } catch (error) {
      if (mounted && _runId == runId) {
        setState(() => _error = _message(error));
      }
    } finally {
      if (mounted && _runId == runId) {
        setState(() {
          _runId = null;
          _canceling = false;
        });
      }
    }
  }

  void _cancel() {
    final runId = _runId;
    if (runId == null || _canceling) return;
    setState(() => _canceling = true);
    widget.service.cancel(runId);
  }

  @override
  void dispose() {
    final runId = _runId;
    if (runId != null) widget.service.cancel(runId);
    _preparation?.dispose();
    super.dispose();
  }

  String _message(Object error) => error is AiAssistException
      ? error.message
      : 'Could not prepare or generate Code Review.';

  @override
  Widget build(BuildContext context) {
    final preparation = _preparation;
    final result = _result;
    final scope = widget.request.filePath ?? 'All changed files';
    final height = MediaQuery.sizeOf(context).height;
    final visible =
        result?.findings
            .where(
              (finding) => _severity == null || finding.severity == _severity,
            )
            .toList(growable: false) ??
        const <CodeReviewFinding>[];
    return AlertDialog(
      title: const Text('AI Code Review'),
      content: SizedBox(
        width: 720,
        height: (height * 0.62).clamp(160.0, 560.0),
        child: CustomScrollView(
          slivers: [
            SliverToBoxAdapter(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    scope,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                  const SizedBox(height: 8),
                  const Text(
                    'Review uses the original committed diff, not the current working tree or condensed preview. '
                    'The selected Agent receives the diff only. It does not modify code. '
                    'Binary and metadata-only changes are not reviewed, and findings require human verification.',
                  ),
                  if (preparation != null) ...[
                    const SizedBox(height: 8),
                    Text(
                      '${agentDisplayName(preparation.agentType)} · '
                      '${preparation.model.isEmpty ? 'Agent default' : preparation.model} · '
                      '${preparation.chunks.length} chunks · '
                      '${(preparation.rawBytes / 1024).toStringAsFixed(1)} KiB',
                    ),
                  ],
                  if (_preparing) ...[
                    const SizedBox(height: 12),
                    const LinearProgressIndicator(),
                    const Text('Preparing committed diff…'),
                  ],
                  if (_running && preparation != null) ...[
                    const SizedBox(height: 12),
                    LinearProgressIndicator(
                      value: _completed / preparation.chunks.length,
                    ),
                    Text(
                      _canceling
                          ? 'Canceling…'
                          : 'Reviewed $_completed / ${preparation.chunks.length} chunks',
                    ),
                  ],
                  if (_error != null) ...[
                    const SizedBox(height: 12),
                    Text(
                      _error!,
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  ],
                  if (result == null &&
                      !_preparing &&
                      !_running &&
                      _error == null)
                    const Padding(
                      padding: EdgeInsets.only(top: 12),
                      child: Text(
                        'Select Run review to send the diff to the configured Agent.',
                      ),
                    ),
                  if (result != null) ...[
                    const Divider(),
                    Text(
                      '${result.findings.length} findings${_cached ? ' · Cached' : ''}',
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    if (result.skippedChunks > 0)
                      Text(
                        '${result.skippedChunks} chunks without textual changes were skipped.',
                      ),
                    if (result.findings.isNotEmpty)
                      Wrap(
                        spacing: 6,
                        children: [
                          ChoiceChip(
                            label: const Text('All'),
                            selected: _severity == null,
                            onSelected: (_) => setState(() => _severity = null),
                          ),
                          for (final severity in CodeReviewSeverity.values)
                            ChoiceChip(
                              label: Text(
                                '${severity.name} '
                                '(${result.findings.where((item) => item.severity == severity).length})',
                              ),
                              selected: _severity == severity,
                              onSelected: (_) =>
                                  setState(() => _severity = severity),
                            ),
                        ],
                      ),
                    if (result.findings.isEmpty)
                      const Text(
                        'No actionable findings were returned for the reviewed textual diff. '
                        'This is not a guarantee that the changes are defect-free.',
                      ),
                  ],
                ],
              ),
            ),
            SliverList.builder(
              itemCount: visible.length,
              itemBuilder: (context, index) =>
                  _FindingTile(finding: visible[index]),
            ),
            if (result != null && _severity == null)
              SliverToBoxAdapter(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    const SizedBox(height: 12),
                    Text(
                      'Review summaries',
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    for (final summary in result.summaries)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 4),
                        child: SelectableText(summary),
                      ),
                  ],
                ),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Close'),
        ),
        if (_running)
          TextButton(
            onPressed: _canceling ? null : _cancel,
            child: const Text('Cancel review'),
          )
        else if (!_preparing)
          FilledButton(
            onPressed: preparation == null
                ? () => unawaited(_prepare())
                : () => unawaited(
                    _generate(regenerate: result != null || _error != null),
                  ),
            child: Text(
              preparation == null
                  ? 'Retry preparation'
                  : result == null
                  ? 'Run review'
                  : 'Run again',
            ),
          ),
      ],
    );
  }
}

class _FindingTile extends StatelessWidget {
  const _FindingTile({required this.finding});

  final CodeReviewFinding finding;

  @override
  Widget build(BuildContext context) {
    final anchor = finding.anchor;
    return Card(
      margin: const EdgeInsets.symmetric(vertical: 4),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              '${finding.severity.name.toUpperCase()} · ${finding.title}',
              style: Theme.of(context).textTheme.titleSmall,
            ),
            const SizedBox(height: 4),
            SelectableText(
              '${anchor.path}:${anchor.line} (${anchor.side.name})',
              style: Theme.of(context).textTheme.labelMedium
                  ?.copyWith(fontFamily: 'JetBrains Mono'),
            ),
            const SizedBox(height: 6),
            SelectableText(finding.explanation),
            const SizedBox(height: 6),
            SelectableText(
              anchor.evidence,
              style: const TextStyle(fontFamily: 'JetBrains Mono'),
            ),
            const SizedBox(height: 6),
            SelectableText('Suggested fix: ${finding.suggestion}'),
          ],
        ),
      ),
    );
  }
}
