import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/application/mobile_committed_review_cache.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart'
    show MobileGitDiffArea;
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

String _title(MobileCommittedAiReviewKind kind) => switch (kind) {
  MobileCommittedAiReviewKind.readingDiff => 'AI Reading Diff',
  MobileCommittedAiReviewKind.codeReview => 'AI Code Review',
};

/// Compact shared entry point for both committed comparison and file patch.
class MobileGitAiReviewMenu extends StatelessWidget {
  const MobileGitAiReviewMenu({super.key, required this.onSelected});
  final ValueChanged<MobileCommittedAiReviewKind> onSelected;

  @override
  Widget build(BuildContext context) =>
      PopupMenuButton<MobileCommittedAiReviewKind>(
        tooltip: mobileText(context, 'AI diff review'),
        icon: const Icon(Icons.auto_awesome_outlined),
        onSelected: onSelected,
        itemBuilder: (_) => [
          for (final kind in MobileCommittedAiReviewKind.values)
            PopupMenuItem(value: kind, child: MobileText(_title(kind))),
        ],
      );
}

class WorkspaceGitAiReviewScreen extends ConsumerWidget {
  const WorkspaceGitAiReviewScreen({
    super.key,
    required this.hostId,
    required this.selection,
  });
  final String hostId;
  final MobileCommittedAiReviewSelection selection;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final connection = ref.watch(hostConnectionControllerProvider(hostId));
    final client = connection.asData?.value;
    return Scaffold(
      appBar: AppBar(title: MobileText(_title(selection.kind))),
      body: SafeArea(
        child: client == null
            ? const Center(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText(
                    'Host connection unavailable. Reconnect and prepare the review again.',
                  ),
                ),
              )
            : !client.supportsCommittedAiReview ||
                  (selection.workingTreeArea != null &&
                      !client.supportsWorkingTreeReadingDiff)
            ? const Center(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText(
                    'Update the Host to use this AI review scope.',
                  ),
                ),
              )
            : MobileGitAiReviewPanel(
                key: ObjectKey(client),
                client: client,
                selection: selection,
              ),
      ),
    );
  }
}

/// Explicitly choose a working-tree scope rather than silently broaden a
/// single area's diff to all files.
class MobileWorkingTreeReadingDiffMenu extends StatelessWidget {
  const MobileWorkingTreeReadingDiffMenu({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
    required this.area,
    this.allowAllFiles = false,
  });
  final String hostId, workspaceId;
  final String? relativePath;
  final MobileGitDiffArea? area;
  final bool allowAllFiles;

  @override
  Widget build(BuildContext context) {
    final selected = area == null
        ? MobileReadingDiffArea.all
        : MobileReadingDiffArea.values.firstWhere(
            (value) => value.name == area!.name,
          );
    return PopupMenuButton<MobileCommittedAiReviewSelection>(
      tooltip: mobileText(context, 'AI Reading Diff'),
      icon: const Icon(Icons.auto_awesome_outlined),
      onSelected: (selection) => Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) =>
              WorkspaceGitAiReviewScreen(hostId: hostId, selection: selection),
        ),
      ),
      itemBuilder: (_) => [
        if (relativePath == null)
          for (final scope in MobileReadingDiffArea.values)
            PopupMenuItem(
              value: MobileCommittedAiReviewSelection.workingTree(
                workspaceId: workspaceId,
                area: scope,
              ),
              child: MobileText(switch (scope) {
                MobileReadingDiffArea.all => 'Review all working-tree changes',
                .staged => 'Review staged',
                .unstaged => 'Review unstaged',
                .untracked => 'Review untracked',
              }),
            ),
        if (relativePath != null)
          PopupMenuItem(
            value: MobileCommittedAiReviewSelection.workingTree(
              workspaceId: workspaceId,
              area: selected,
              relativePath: relativePath,
            ),
            child: Text(
              area == null
                  ? mobileText(context, 'Review all areas for this file')
                  : mobileText(context, switch (selected) {
                      MobileReadingDiffArea.all =>
                        'Review all areas for this file',
                      .staged => 'Review staged changes',
                      .unstaged => 'Review unstaged changes',
                      .untracked => 'Review untracked changes',
                    }),
            ),
          ),
        if (relativePath != null && area != null)
          PopupMenuItem(
            value: MobileCommittedAiReviewSelection.workingTree(
              workspaceId: workspaceId,
              area: MobileReadingDiffArea.all,
              relativePath: relativePath,
            ),
            child: const MobileText('Review all areas for this file'),
          ),
        if (relativePath != null && allowAllFiles)
          PopupMenuItem(
            value: MobileCommittedAiReviewSelection.workingTree(
              workspaceId: workspaceId,
              area: MobileReadingDiffArea.all,
            ),
            child: const MobileText('Review all working-tree changes'),
          ),
      ],
    );
  }
}

/// The panel owns exactly one run. It never sends code on entry and discards
/// late results after back navigation, cancellation or connection replacement.
class MobileGitAiReviewPanel extends StatefulWidget {
  const MobileGitAiReviewPanel({
    super.key,
    required this.client,
    required this.selection,
  });
  final MobileCommittedAiReviewClient client;
  final MobileCommittedAiReviewSelection selection;

  @override
  State<MobileGitAiReviewPanel> createState() => _MobileGitAiReviewPanelState();
}

class _MobileGitAiReviewPanelState extends State<MobileGitAiReviewPanel>
    with WidgetsBindingObserver {
  MobileCommittedAiReviewPreparation? _preparation;
  MobileCommittedAiReviewResult? _result;
  MobileCommittedAiReviewProgress? _progress;
  MobileCodeReviewSeverity? _severity;
  String? _runToken;
  String? _message;
  bool _error = false;
  bool _preparing = true;
  bool _polling = false;
  Timer? _timer;
  int _epoch = 0;
  String? _locale;
  List<String> _readingLines = const [];
  List<List<String>> _workingLines = const [];

  bool get _running => _runToken != null;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final locale = resolveMobileLocale(
      MobileAppLanguage.system,
      Localizations.maybeLocaleOf(context),
    ).toLanguageTag();
    final previous = _locale;
    _locale = locale;
    if (previous == null) {
      unawaited(_prepare());
    } else if (previous != locale && (_result != null || _running)) {
      _retire(widget.client);
      unawaited(_prepare());
    }
  }

  @override
  void didHaveMemoryPressure() {
    MobileCommittedReviewCache.forClient(widget.client).clear();
  }

  @override
  void didUpdateWidget(covariant MobileGitAiReviewPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.client, widget.client) ||
        !_sameSelection(oldWidget.selection, widget.selection)) {
      _retire(oldWidget.client);
      unawaited(_prepare());
    }
  }

  bool _sameSelection(
    MobileCommittedAiReviewSelection a,
    MobileCommittedAiReviewSelection b,
  ) =>
      a.workspaceId == b.workspaceId &&
      a.baseCommit == b.baseCommit &&
      a.targetCommit == b.targetCommit &&
      a.relativePath == b.relativePath &&
      a.kind == b.kind &&
      a.workingTreeArea == b.workingTreeArea &&
      a.includeBranches == b.includeBranches &&
      (a.selectedTag == null
          ? b.selectedTag == null
          : a.selectedTag!.matches(b.selectedTag));

  void _stopPolling() {
    _timer?.cancel();
    _timer = null;
    _polling = false;
  }

  void _retire(MobileCommittedAiReviewClient client) {
    _epoch++;
    final token = _runToken;
    _runToken = null;
    _stopPolling();
    if (token != null) unawaited(_requestCancel(client, token));
  }

  Future<void> _requestCancel(
    MobileCommittedAiReviewClient client,
    String token,
  ) async {
    try {
      await client.cancelCommittedAiReview(token);
    } catch (_) {
      // The Host also cancels on connection loss. Never accept a late result.
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if ((state == AppLifecycleState.paused ||
            state == AppLifecycleState.detached) &&
        _running) {
      _cancel();
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _retire(widget.client);
    super.dispose();
  }

  bool _current(int epoch, MobileCommittedAiReviewClient client) =>
      mounted && epoch == _epoch && identical(client, widget.client);

  Future<void> _prepare({bool restoreResult = true}) async {
    if (_running) return;
    final epoch = ++_epoch;
    final client = widget.client;
    setState(() {
      _preparing = true;
      _preparation = null;
      _result = null;
      _readingLines = const [];
      _workingLines = const [];
      _progress = null;
      _severity = null;
      _message = null;
      _error = false;
    });
    try {
      if (!client.supportsCommittedAiReview) {
        throw UnsupportedError('Host update required');
      }
      final prepared = await client.prepareCommittedAiReview(widget.selection);
      if (!_current(epoch, client)) return;
      final cached = MobileCommittedReviewCache.forClient(client)
          .recall(prepared, _locale!);
      setState(() {
        _preparation = prepared;
        if (restoreResult && cached != null) _showResult(cached);
      });
    } catch (_) {
      if (!_current(epoch, client)) return;
      setState(() {
        _message = 'Could not prepare the committed diff. Check Host AI Assist settings, commit scope or diff size.';
        _error = true;
      });
    } finally {
      if (_current(epoch, client)) setState(() => _preparing = false);
    }
  }

  Future<void> _poll(
    int epoch,
    MobileCommittedAiReviewClient client,
    String token,
  ) async {
    if (!_current(epoch, client) || _runToken != token || _polling) return;
    _polling = true;
    try {
      final progress = await client.committedAiReviewProgress(token);
      if (!_current(epoch, client) || _runToken != token) return;
      if (progress.active) setState(() => _progress = progress);
    } catch (_) {
      // A transient progress error cannot complete or fail the generation.
      // Its authenticated result/timeout is authoritative.
    } finally {
      if (_current(epoch, client) && _runToken == token) _polling = false;
    }
  }

  void _showResult(MobileCommittedAiReviewResult result) {
    _result = result;
    _readingLines =
        result is MobileReadingDiffResult && result.readingDiff.isNotEmpty
        ? const LineSplitter().convert(result.readingDiff)
        : const [];
    _workingLines = result is MobileWorkingTreeReadingDiffResult
        ? result.sections
              .map(
                (section) => const LineSplitter().convert(section.readingDiff),
              )
              .toList(growable: false)
        : const [];
  }

  void _prepareAgain() => unawaited(_prepare(restoreResult: false));

  void _clearResult() {
    if (_preparation case final prepared?) {
      MobileCommittedReviewCache.forClient(widget.client).forget(prepared);
    }
    unawaited(_prepare());
  }

  Future<void> _generate() async {
    final preparation = _preparation;
    if (_running || _preparing || preparation == null || _result != null) {
      return;
    }
    final epoch = ++_epoch;
    final client = widget.client;
    final token = newMobileCommittedAiReviewToken();
    final locale = _locale!;
    setState(() {
      _runToken = token;
      _progress = null;
      _message = null;
      _error = false;
    });
    _timer = Timer.periodic(
      const Duration(seconds: 1),
      (_) => unawaited(_poll(epoch, client, token)),
    );
    try {
      final result = await client.generateCommittedAiReview(
        preparation,
        requestToken: token,
        confirmed: true,
      );
      if (!_current(epoch, client) || _runToken != token || _locale != locale) {
        return;
      }
      if (!preparation.matches(result.preparation)) {
        throw const FormatException('AI review preparation changed.');
      }
      MobileCommittedReviewCache.forClient(client)
          .remember(preparation, locale, result);
      setState(() => _showResult(result));
    } catch (error) {
      if (!_current(epoch, client) || _runToken != token) return;
      setState(() {
        _preparation = null;
        _error = true;
        _message =
            error is MobileRuntimeConflictException &&
                error.code == 'ai_review_stale'
            ? 'Git changes or AI settings changed. Prepare and confirm again.'
            : 'AI review did not complete. Check the Host agent and prepare again.';
      });
    } finally {
      if (_current(epoch, client) && _runToken == token) {
        _stopPolling();
        setState(() => _runToken = null);
      }
    }
  }

  void _cancel() {
    if (!_running) return;
    _retire(widget.client);
    setState(() {
      _preparation = null;
      _progress = null;
      _message = 'Review canceled locally. Host cancellation requested; late results will be discarded.';
      _error = false;
    });
  }

  String _sha(String? value) => value == null
      ? mobileText(context, '(empty tree)')
      : value.length > 8
      ? value.substring(0, 8)
      : value;

  String _progressText() {
    final progress = _progress;
    if (progress == null ||
        progress.phase == MobileCommittedAiReviewPhase.preparing) {
      return mobileText(context, 'Preparing confirmed review…');
    }
    return switch (progress.phase) {
      MobileCommittedAiReviewPhase.repairing => mobileText(
        context,
        'Repairing Reading Diff plan…',
      ),
      MobileCommittedAiReviewPhase.combining => mobileText(
        context,
        'Validating and combining results…',
      ),
      MobileCommittedAiReviewPhase.canceling => mobileText(
        context,
        'Canceling…',
      ),
      _ => mobileText(context, 'Reviewed {count} / {total} chunks', {
        'count': progress.completedChunks,
        'total': progress.totalChunks,
      }),
    };
  }

  @override
  Widget build(BuildContext context) {
    final preparation = _preparation;
    final result = _result;
    final review = result is MobileCodeReviewResult ? result : null;
    final visible =
        review?.findings
            .where(
              (finding) => _severity == null || finding.severity == _severity,
            )
            .toList(growable: false) ??
        const <MobileCodeReviewFinding>[];
    final progress = _progress;
    return Column(
      children: [
        Expanded(
          child: CustomScrollView(
            slivers: [
              SliverToBoxAdapter(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Text(
                        widget.selection.relativePath ??
                            mobileText(context, 'All changed files'),
                        style: Theme.of(context).textTheme.titleSmall,
                      ),
                      const SizedBox(height: AleraTokens.space4),
                      Text(
                        widget.selection.workingTreeArea == null
                            ? '${_sha(widget.selection.baseCommit)} → ${_sha(widget.selection.targetCommit)}'
                            : mobileText(
                                context,
                                widget.selection.workingTreeArea!.label,
                              ),
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                      const SizedBox(height: AleraTokens.space8),
                      Text(
                        widget.selection.workingTreeArea == null
                            ? mobileText(
                                context,
                                'Only the original committed diff is sent to the configured AI agent. The working tree is not included and no code is modified.',
                              )
                            : mobileText(
                                context,
                                'The selected staged, unstaged or untracked text snapshot will be sent to the configured AI agent only after confirmation. Review sensitive contents first. Unsaved editor buffers are excluded; no file or index is modified.',
                              ),
                      ),
                      if (preparation != null) ...[
                        const SizedBox(height: AleraTokens.space8),
                        Text(
                          '${preparation.agent} · ${preparation.model.isEmpty ? mobileText(context, 'Agent default') : preparation.model}${preparation.reasoning == null ? '' : ' · ${preparation.reasoning}'}',
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                        Text(
                          mobileText(
                            context,
                            preparation.areas.isEmpty
                                ? '{count} files · {chunks} chunks · {size} KiB'
                                : '{count} file-area entries · {chunks} chunks · {size} KiB',
                            {
                              'count': preparation.fileCount,
                              'chunks': preparation.chunkCount,
                              'size': (preparation.rawBytes / 1024)
                                  .toStringAsFixed(1),
                            },
                          ),
                        ),
                        for (final area in preparation.areas)
                          Text(
                            mobileText(
                              context,
                              '{area}: {count} files · {chunks} chunks',
                              {
                                'area': mobileText(context, area.area.label),
                                'count': area.fileCount,
                                'chunks': area.chunkCount,
                              },
                            ),
                          ),
                        if (preparation.skippedChunks > 0)
                          Text(
                            mobileText(
                              context,
                              '{count} chunks without textual changes will be skipped.',
                              {'count': preparation.skippedChunks},
                            ),
                          ),
                      ],
                      if (_preparing || _running) ...[
                        const SizedBox(height: AleraTokens.space12),
                        LinearProgressIndicator(
                          value:
                              _running &&
                                  progress != null &&
                                  progress.totalChunks > 0
                              ? progress.completedChunks / progress.totalChunks
                              : null,
                        ),
                        const SizedBox(height: AleraTokens.space4),
                        Text(
                          _preparing
                              ? mobileText(context, 'Preparing Git diff…')
                              : _progressText(),
                        ),
                      ],
                      if (_message != null) ...[
                        const SizedBox(height: AleraTokens.space8),
                        Text(
                          mobileText(context, _message!),
                          style: TextStyle(
                            color: _error
                                ? Theme.of(context).colorScheme.error
                                : null,
                          ),
                        ),
                      ],
                      if (preparation != null &&
                          !_running &&
                          !_preparing &&
                          result == null)
                        const Padding(
                          padding: EdgeInsets.only(top: AleraTokens.space12),
                          child: MobileText(
                            'Select Run review to confirm sending this diff to the displayed AI agent.',
                          ),
                        ),
                      if (result is MobileReadingDiffResult) ...[
                        const Divider(),
                        Text(
                          mobileText(context, 'Reading Diff · non-applicable'),
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                        Text(
                          mobileText(
                            context,
                            'Retained {count} / {total} changed lines',
                            {
                              'count': result.retainedChangedLines,
                              'total': result.changedLines,
                            },
                          ),
                        ),
                        const SizedBox(height: AleraTokens.space8),
                        SelectableText(result.summary),
                        const SizedBox(height: AleraTokens.space8),
                        const MobileText(
                          'Condensed display only. Original line coordinates and patch application are not available in this view.',
                        ),
                        if (_readingLines.isEmpty)
                          const MobileText(
                            'No rows remain after condensation.',
                          ),
                      ],
                      if (result is MobileWorkingTreeReadingDiffResult) ...[
                        const Divider(),
                        Text(
                          mobileText(context, 'Reading Diff · non-applicable'),
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                        Text(
                          mobileText(
                            context,
                            'Retained {count} / {total} changed lines',
                            {
                              'count': result.retainedChangedLines,
                              'total': result.changedLines,
                            },
                          ),
                        ),
                        const MobileText(
                          'Each area is interpreted separately. Results reflect the confirmed snapshot, not later edits.',
                        ),
                      ],
                      if (review != null) ...[
                        const Divider(),
                        Text(
                          mobileText(context, '{count} findings', {
                            'count': review.findings.length,
                          }),
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                        if (review.skippedChunks > 0)
                          Text(
                            mobileText(
                              context,
                              '{count} non-textual chunks skipped.',
                              {'count': review.skippedChunks},
                            ),
                          ),
                        if (review.findings.isEmpty)
                          const MobileText(
                            'No actionable findings were returned for the reviewed textual diff. This does not guarantee that the changes are defect-free.',
                          ),
                        if (review.findings.isNotEmpty)
                          Wrap(
                            spacing: AleraTokens.space4,
                            children: [
                              ChoiceChip(
                                label: const MobileText('All'),
                                selected: _severity == null,
                                onSelected: (_) =>
                                    setState(() => _severity = null),
                              ),
                              for (final severity
                                  in MobileCodeReviewSeverity.values)
                                ChoiceChip(
                                  label: Text(
                                    '${mobileText(context, severity.name)} (${review.findings.where((item) => item.severity == severity).length})',
                                  ),
                                  selected: _severity == severity,
                                  onSelected: (_) =>
                                      setState(() => _severity = severity),
                                ),
                            ],
                          ),
                      ],
                    ],
                  ),
                ),
              ),
              if (result is MobileReadingDiffResult)
                SliverList.builder(
                  itemCount: _readingLines.length,
                  itemBuilder: (context, index) =>
                      _ReadingRow(line: _readingLines[index]),
                ),
              if (result is MobileWorkingTreeReadingDiffResult)
                for (
                  var index = 0;
                  index < result.sections.length;
                  index++
                ) ...[
                  SliverToBoxAdapter(
                    child: Padding(
                      padding: AleraTokens.contentPadding,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          const Divider(),
                          Text(
                            mobileText(
                              context,
                              result.sections[index].area.label,
                            ),
                            style: Theme.of(context).textTheme.titleSmall,
                          ),
                          Text(
                            mobileText(
                              context,
                              'Retained {count} / {total} changed lines',
                              {
                                'count':
                                    result.sections[index].retainedChangedLines,
                                'total': result.sections[index].changedLines,
                              },
                            ),
                          ),
                          const SizedBox(height: AleraTokens.space8),
                          SelectableText(result.sections[index].summary),
                        ],
                      ),
                    ),
                  ),
                  SliverList.builder(
                    itemCount: _workingLines[index].length,
                    itemBuilder: (context, row) =>
                        _ReadingRow(line: _workingLines[index][row]),
                  ),
                ],
              if (review != null) ...[
                SliverList.builder(
                  itemCount: visible.length,
                  itemBuilder: (context, index) =>
                      _FindingCard(finding: visible[index]),
                ),
                if (_severity == null)
                  SliverToBoxAdapter(
                    child: Padding(
                      padding: AleraTokens.contentPadding,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            mobileText(context, 'Review summaries'),
                            style: Theme.of(context).textTheme.titleSmall,
                          ),
                          for (final summary in review.summaries)
                            Padding(
                              padding: const EdgeInsets.only(
                                top: AleraTokens.space8,
                              ),
                              child: SelectableText(summary),
                            ),
                        ],
                      ),
                    ),
                  ),
              ],
            ],
          ),
        ),
        const Divider(height: 1),
        Padding(
          padding: AleraTokens.contentPadding,
          child: SizedBox(
            width: double.infinity,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _running
                    ? OutlinedButton.icon(
                        onPressed: _cancel,
                        icon: const Icon(Icons.stop_circle_outlined),
                        label: const MobileText('Cancel review'),
                      )
                    : FilledButton(
                        onPressed: _preparing
                            ? null
                            : preparation == null || result != null
                            ? _prepareAgain
                            : () => unawaited(_generate()),
                        child: Text(
                          result != null
                              ? mobileText(context, 'Prepare again')
                              : preparation == null
                              ? mobileText(context, 'Retry preparation')
                              : mobileText(context, 'Run review'),
                        ),
                      ),
                if (result != null && widget.selection.workingTreeArea == null)
                  TextButton(
                    onPressed: _clearResult,
                    child: const MobileText('Clear'),
                  ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _ReadingRow extends StatelessWidget {
  const _ReadingRow({required this.line});
  final String line;
  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final color = line.startsWith('+')
        ? scheme.tertiary
        : line.startsWith('-')
        ? scheme.error
        : scheme.onSurface;
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: 2,
      ),
      child: Text(
        line.isEmpty ? ' ' : line,
        style: TextStyle(
          fontFamily: 'JetBrains Mono',
          fontSize: 12,
          color: color,
        ),
      ),
    );
  }
}

class _FindingCard extends StatelessWidget {
  const _FindingCard({required this.finding});
  final MobileCodeReviewFinding finding;
  @override
  Widget build(BuildContext context) => Card(
    margin: const EdgeInsets.symmetric(
      horizontal: AleraTokens.space12,
      vertical: AleraTokens.space4,
    ),
    child: Padding(
      padding: AleraTokens.contentPadding,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            '${mobileText(context, finding.severity.name).toUpperCase()} · ${finding.title}',
            style: Theme.of(context).textTheme.titleSmall,
          ),
          const SizedBox(height: AleraTokens.space4),
          SelectableText(
            '${finding.path}:${finding.line} (${mobileText(context, finding.side.name)})',
            style: Theme.of(context).textTheme.labelMedium,
          ),
          const SizedBox(height: AleraTokens.space8),
          SelectableText(finding.explanation),
          const SizedBox(height: AleraTokens.space8),
          SelectableText(
            finding.evidence,
            style: const TextStyle(fontFamily: 'JetBrains Mono'),
          ),
          const SizedBox(height: AleraTokens.space8),
          SelectableText(
            mobileText(context, 'Suggested fix: {suggestion}', {
              'suggestion': finding.suggestion,
            }),
          ),
        ],
      ),
    ),
  );
}
