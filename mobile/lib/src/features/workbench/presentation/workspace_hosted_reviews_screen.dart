import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/terminal/application/tabs_controller.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_hosted_review_comment_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_hosted_review_comment_pager.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_hosted_review_task_actions.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_hosted_review_task_body.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_hosted_review_comment_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

final _logger = Logger('WorkspaceHostedReviewsScreen');

class const WorkspaceHostedReviewsScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final connection = ref.watch(hostConnectionControllerProvider(hostId));
    final client = connection.asData?.value;
    if (connection.isLoading ||
        client == null ||
        !client.supportsWorkspaceGitHostedReview) {
      return Scaffold(
        appBar: AppBar(title: const MobileText('Pull Requests')),
        body: Center(
          child: MobileText(
            connection.isLoading
                ? 'Connecting to Host…'
                : 'Hosted reviews require a connected, updated Host.',
          ),
        ),
      );
    }
    return MobileHostedReviewBrowser(
      key: ObjectKey(client),
      client: client,
      workspaceId: workspaceId,
      onNativeDiffOpened: (opened) async {
        final connection = ref.read(hostConnectionControllerProvider(hostId));
        if (!context.mounted ||
            connection.isLoading ||
            !identical(connection.asData?.value, client) ||
            opened.workspace.id != workspaceId) {
          throw StateError(
            'Host connection changed. Open the saved workspace tab again.',
          );
        }
        ref.invalidate(tabsControllerProvider(hostId, workspaceId));
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => Consumer(
              builder: (context, ref, _) {
                final connection = ref.watch(
                  hostConnectionControllerProvider(hostId),
                );
                if (connection.isLoading ||
                    !identical(connection.asData?.value, client)) {
                  return Scaffold(
                    appBar: AppBar(
                      title: const MobileText('Pull Request Diff'),
                    ),
                    body: const Center(
                      child: MobileText(
                        'Host connection changed. Open the saved workspace tab again.',
                      ),
                    ),
                  );
                }
                return WorkspaceTabsScreen(
                  hostId: hostId,
                  workspace: opened.workspace,
                  initialTabId: opened.tab.id,
                  selectFallbackTab: false,
                );
              },
            ),
          ),
        );
      },
      onOpenCommentLocation: client.supportsCodexWorkspaceFiles
          ? (location) async {
              if (!context.mounted ||
                  !identical(
                    ref.read(hostConnectionControllerProvider(hostId)).value,
                    client,
                  )) {
                return;
              }
              await Navigator.of(context).push<void>(
                MaterialPageRoute<void>(
                  builder: (_) => Consumer(
                    builder: (context, ref, _) {
                      final connection = ref.watch(
                        hostConnectionControllerProvider(hostId),
                      );
                      if (connection.isLoading ||
                          !identical(connection.asData?.value, client)) {
                        return Scaffold(
                          appBar: AppBar(
                            title: const MobileText('Review Location'),
                          ),
                          body: const Center(
                            child: MobileText(
                              'Host connection changed. Return to the pull request.',
                            ),
                          ),
                        );
                      }
                      return WorkspaceFileViewerScreen(
                        hostId: hostId,
                        workspaceId: workspaceId,
                        relativePath: location.relativePath,
                        initialReviewLine: location.line,
                        expectedClient: client,
                      );
                    },
                  ),
                ),
              );
            }
          : null,
    );
  }
}

/// Scoped to one live connection; discarded if the Host is replaced.
class MobileHostedReviewBrowser extends StatefulWidget {
  const MobileHostedReviewBrowser({
    super.key,
    required this.client,
    required this.workspaceId,
    this.onOpenCommentLocation,
    this.onNativeDiffOpened,
  });
  final Future<void> Function(MobileOpenedReviewDiff opened)?
  onNativeDiffOpened;
  final Future<void> Function(({String relativePath, int? line}) location)?
  onOpenCommentLocation;
  final MobileHostedReviewClient client;
  final String workspaceId;
  @override
  State<MobileHostedReviewBrowser> createState() =>
      _MobileHostedReviewBrowserState();
}

class _MobileHostedReviewBrowserState extends State<MobileHostedReviewBrowser> {
  late Future<MobileHostedReviewList> _list;
  Future<MobileHostedReviewDetail>? _detail;
  MobileHostedReviewList? _selectedList;
  int? _selectedNumber;
  Future<MobileHostedReviewContent>? _content;
  MobileHostedReview? _contentReview;
  MobileHostedReviewContentKind? _contentKind;
  int? _selectedFile;
  MobileHostedReviewCommentActions? _commentActions;
  MobileHostedReviewTaskActions? _taskActions;
  MobileHostedReviewCommentPager? _commentPager;
  MobileHostedReviewCommentCategory? _commentFilter;
  int _contentGeneration = 0;
  bool _composingComment = false;
  bool _openingNativeDiff = false;
  bool _changingBinding = false;
  bool _bindingStale = false;
  bool _readingList = false;
  int _bindingEpoch = 0;
  StreamSubscription<void>? _bindingEvents;
  bool get _commentBusy =>
      _openingNativeDiff ||
      _changingBinding ||
      _composingComment ||
      (_commentActions?.busy ?? false) ||
      (_taskActions?.busy ?? false);

  MobileHostedReviewBindingClient? get _bindingPort {
    final client = widget.client;
    if (client is! MobileHostedReviewBindingClient) return null;
    final port = client as MobileHostedReviewBindingClient;
    return port.supportsWorkspaceGitHostedReviewBinding ? port : null;
  }

  Future<MobileHostedReviewList> _readList() async {
    final version = _bindingEpoch;
    _readingList = true;
    try {
      final result = await _logged(
        widget.client.hostedReviews(widget.workspaceId),
      );
      if (mounted && version == _bindingEpoch) _bindingStale = false;
      return result;
    } finally {
      _readingList = false;
    }
  }

  void _bindingEvent() {
    if (!mounted) return;
    setState(() {
      _bindingEpoch++;
      _bindingStale = true;
      // Never interrupt a comment draft or a native diff. A list that is
      // already being read may be stale, so leave its refresh action enabled.
      if (_detail == null && !_commentBusy && !_readingList) {
        _list = _readList();
      }
    });
  }

  bool _bindingEnabled(MobileHostedReviewList snapshot) =>
      _bindingPort != null &&
      snapshot.bindingKnown &&
      !_bindingStale &&
      !_commentBusy;

  Future<void> _linkExisting(MobileHostedReviewList snapshot) async {
    if (!_bindingEnabled(snapshot)) return;
    final number = await showDialog<int>(
      context: context,
      builder: (context) {
        int? selected;
        return StatefulBuilder(
          builder: (context, setDialogState) => AlertDialog(
            title: const MobileText('Link Existing Pull Request'),
            content: TextField(
              autofocus: true,
              decoration: InputDecoration(
                labelText: mobileText(context, 'PR number or URL'),
                helperText: snapshot.repository,
              ),
              onChanged: (input) => setDialogState(() {
                selected = parseMobileHostedReviewReference(
                  input,
                  snapshot.repository,
                );
              }),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: selected == null
                    ? null
                    : () => Navigator.pop(context, selected),
                child: const MobileText('Link'),
              ),
            ],
          ),
        );
      },
    );
    if (!mounted || number == null || !_bindingEnabled(snapshot)) return;
    await _changeBinding(snapshot, number, false, confirmed: true);
  }

  Future<void> _changeBinding(
    MobileHostedReviewList snapshot,
    int number,
    bool dismiss, {
    bool confirmed = false,
  }) async {
    final port = _bindingPort;
    if (port == null || !_bindingEnabled(snapshot)) return;
    if (!confirmed) {
      final approved = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: MobileText(
            dismiss ? 'Unlink Pull Request' : 'Link Pull Request',
          ),
          content: MobileText(
            dismiss
                ? 'Unlink #{number} from this workspace? The pull request stays open on GitHub.'
                : 'Link #{number} to this workspace? This replaces any previous link.',
            values: {'number': number},
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: MobileText(dismiss ? 'Unlink' : 'Link'),
            ),
          ],
        ),
      );
      if (!mounted || approved != true || !_bindingEnabled(snapshot)) return;
    }
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _changingBinding = true);
    try {
      await port.setHostedReviewBinding(
        MobileHostedReviewBindingSubmission(
          snapshot: snapshot,
          number: number,
          dismiss: dismiss,
        ),
      );
      if (!mounted) return;
      _bindingStale = true;
      _backToList();
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              dismiss ? 'Pull request unlinked' : 'Pull request linked',
            ),
          ),
        );
      }
    } on Object catch (error, stack) {
      _logger.warning(
        'Pull request binding not confirmed',
        error.runtimeType,
        stack,
      );
      if (mounted) {
        setState(() => _bindingStale = true);
        if (messenger.mounted) {
          messenger.showSnackBar(
            const SnackBar(
              content: MobileText(
                'Binding not confirmed. Refresh pull requests before trying again.',
              ),
            ),
          );
        }
      }
    } finally {
      if (mounted) setState(() => _changingBinding = false);
    }
  }

  Widget _bindingNotice() => const MobileText(
    'Pull request binding changed. Refresh the list before linking or unlinking.',
  );

  MobileHostedReviewNativeDiffClient? get _nativeDiffPort {
    final client = widget.client;
    if (widget.onNativeDiffOpened == null ||
        client is! MobileHostedReviewNativeDiffClient) {
      return null;
    }
    final port = client as MobileHostedReviewNativeDiffClient;
    return port.supportsWorkspaceGitOpenHostedReviewDiff ? port : null;
  }

  Future<void> _openNativeDiff(MobileHostedReview review) async {
    final port = _nativeDiffPort;
    final snapshot = _selectedList;
    if (port == null ||
        snapshot == null ||
        _commentBusy ||
        _selectedNumber != review.number) {
      return;
    }
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _openingNativeDiff = true);
    try {
      final opened = await port.openHostedReviewDiff(snapshot, review);
      if (!mounted || !identical(snapshot, _selectedList)) return;
      await widget.onNativeDiffOpened!(opened);
    } on Object catch (error, stack) {
      _logger.warning(
        'Native pull request diff not confirmed',
        error.runtimeType,
        stack,
      );
      if (mounted && messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText(
              'Native diff not confirmed. Refresh the review or check the workspace tabs before retrying.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _openingNativeDiff = false);
    }
  }

  Future<T> _logged<T>(Future<T> future) async {
    try {
      return await future;
    } on Object catch (error, stack) {
      _logger.warning('Hosted review request failed', error.runtimeType, stack);
      rethrow;
    }
  }

  @override
  void initState() {
    super.initState();
    _list = _readList();
    _bindingEvents = _bindingPort?.hostedReviewBindingChanges.listen(
      (_) => _bindingEvent(),
    );
  }

  @override
  void dispose() {
    _bindingEvents?.cancel();
    super.dispose();
  }

  void _refresh() {
    if (_commentBusy) return;
    if (_bindingStale && _contentKind == null && _detail != null) {
      _backToList();
      return;
    }
    setState(() {
      if (_contentKind case final kind?) {
        _selectedFile = null;
        _content = _loadContent(_contentReview!, kind);
      } else if (_selectedList case final snapshot?) {
        _detail = _logged(
          widget.client.hostedReviewDetail(snapshot, _selectedNumber!),
        );
      } else {
        _list = _readList();
      }
    });
  }

  void _open(MobileHostedReviewList snapshot, int number) {
    setState(() {
      _selectedList = snapshot;
      _selectedNumber = number;
      _detail = _logged(widget.client.hostedReviewDetail(snapshot, number));
    });
  }

  void _openContent(
    MobileHostedReview review,
    MobileHostedReviewContentKind kind,
  ) {
    setState(() {
      _contentReview = review;
      _contentKind = kind;
      _selectedFile = null;
      if (kind == .comments) {
        _commentFilter = null;
        final client = widget.client;
        final taskPort = client is MobileHostedReviewTaskClient
            ? client as MobileHostedReviewTaskClient
            : null;
        if (taskPort != null &&
            taskPort.supportsWorkspaceGitHostedReviewTask &&
            const {'open', 'draft'}.contains(review.state)) {
          final existing = _taskActions;
          if (existing == null || !identical(existing.review, review)) {
            _taskActions = MobileHostedReviewTaskActions(
              client: taskPort,
              snapshot: _selectedList!,
              review: review,
            );
          }
        } else {
          _taskActions = null;
        }
        final port = client is MobileHostedReviewCommentClient
            ? client as MobileHostedReviewCommentClient
            : null;
        if (port != null &&
            port.supportsWorkspaceGitHostedReviewComment &&
            const {'open', 'draft'}.contains(review.state)) {
          final existing = _commentActions;
          if (existing == null || !identical(existing.review, review)) {
            _commentActions = MobileHostedReviewCommentActions(
              client: port,
              snapshot: _selectedList!,
              review: review,
            );
          }
        } else {
          _commentActions = null;
        }
      }
      _content = _loadContent(review, kind);
    });
  }

  Future<MobileHostedReviewContent> _loadContent(
    MobileHostedReview review,
    MobileHostedReviewContentKind kind,
  ) async {
    final generation = ++_contentGeneration;
    _commentPager = null;
    final owner = _commentActions;
    final taskOwner = _taskActions;
    final wasUnconfirmed = owner?.unconfirmedDraft != null;
    final snapshot = _selectedList!;
    final value = await _logged(
      widget.client.hostedReviewContent(snapshot, review, kind),
    );
    if (!mounted || generation != _contentGeneration) return value;
    final client = widget.client;
    if (kind == .comments && client is MobileHostedReviewCommentPageClient) {
      final port = client as MobileHostedReviewCommentPageClient;
      if (port.supportsWorkspaceGitHostedReviewPaging) {
        _commentPager = MobileHostedReviewCommentPager(
          client: port,
          snapshot: snapshot,
          review: review,
          initial: value,
        );
      }
    }
    if (kind == .comments && identical(taskOwner, _taskActions)) {
      taskOwner?.discussionRefreshed();
    }
    if (kind == .comments &&
        wasUnconfirmed &&
        identical(owner, _commentActions)) {
      owner?.discussionRefreshed();
    }
    return value;
  }

  Future<void> _loadMoreComments() async {
    final pager = _commentPager;
    if (pager == null || pager.busy || _commentBusy) return;
    final future = pager.loadMore(
      _commentFilter,
      onError: (error, stack) {
        _logger.warning('Hosted review page failed', error.runtimeType, stack);
      },
    );
    setState(() {});
    try {
      await future;
    } finally {
      if (mounted && identical(pager, _commentPager)) setState(() {});
    }
  }

  Future<void> _changeTask(
    MobileHostedReviewComment comment,
    int index,
    bool checked,
  ) async {
    final owner = _taskActions;
    if (owner == null ||
        !owner.canChange(comment) ||
        _commentBusy ||
        _commentPager?.busy == true) {
      return;
    }
    final messenger = ScaffoldMessenger.of(context);
    final pending = owner.change(comment, index, checked);
    setState(() {});
    try {
      await pending;
    } on Object catch (error, stack) {
      _logger.warning(
        'Review task update not confirmed',
        error.runtimeType,
        stack,
      );
      if (mounted && messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText(
              'Task update not confirmed. Refresh the discussion.',
            ),
          ),
        );
      }
    } finally {
      if (mounted && identical(owner, _taskActions)) setState(() {});
    }
  }

  Future<void> _composeComment({MobileHostedReviewComment? parent}) async {
    final actions = _commentActions;
    if (actions == null || !actions.canSubmit || _commentBusy) return;
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _composingComment = true);
    String? body;
    try {
      body = await showDialog<String>(
        context: context,
        barrierDismissible: false,
        builder: (_) => MobileHostedReviewCommentDialog(
          repository: actions.snapshot.repository,
          number: actions.review.number,
          parent: parent,
        ),
      );
    } finally {
      if (mounted) setState(() => _composingComment = false);
    }
    if (!mounted || body == null || !identical(actions, _commentActions)) {
      return;
    }
    final future = actions.submit(body, parent: parent);
    setState(() {});
    try {
      await future;
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Comment submitted to {repository} #{number}',
              values: {
                'repository': actions.snapshot.repository,
                'number': actions.review.number,
              },
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning(
        'Hosted comment submission not confirmed',
        error.runtimeType,
        trace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText(
              'Comment delivery not confirmed. Refresh the discussion before submitting again.',
            ),
          ),
        );
      }
    } finally {
      if (mounted && identical(actions, _commentActions)) setState(() {});
    }
  }

  void _back() {
    if (_commentBusy) return;
    if (_selectedFile != null) {
      setState(() => _selectedFile = null);
      return;
    }
    if (_content != null) {
      setState(() {
        _contentGeneration++;
        _commentPager = null;
        _commentFilter = null;
        _content = null;
        _contentKind = null;
        _contentReview = null;
      });
      return;
    }
    _backToList();
  }

  void _backToList() {
    setState(() {
      _commentActions = null;
      _taskActions = null;
      _selectedList = null;
      _selectedNumber = null;
      _detail = null;
      if (_bindingStale) _list = _readList();
    });
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: _detail == null && !_commentBusy,
    onPopInvokedWithResult: (didPop, _) {
      if (!didPop && _detail != null) _back();
    },
    child: Scaffold(
      appBar: AppBar(
        leading: _detail == null ? null : BackButton(onPressed: _back),
        title: MobileText(
          _contentKind == .comments
              ? 'Review Comments'
              : _contentKind == .comparison
              ? 'PR Comparison'
              : _selectedNumber == null
              ? 'Pull Requests'
              : 'Pull Request #{number}',
          values: {'number': _selectedNumber},
        ),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh Pull Requests'),
            onPressed: _commentBusy ? null : _refresh,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: _content != null
            ? FutureBuilder<MobileHostedReviewContent>(
                future: _content,
                builder: (context, snapshot) =>
                    _result(snapshot, (value) => _contentView(context, value)),
              )
            : _detail != null
            ? FutureBuilder<MobileHostedReviewDetail>(
                future: _detail,
                builder: (context, snapshot) => _result(
                  snapshot,
                  (value) => _detailContent(context, value),
                ),
              )
            : FutureBuilder<MobileHostedReviewList>(
                future: _list,
                builder: (context, snapshot) =>
                    _result(snapshot, (value) => _listContent(context, value)),
              ),
      ),
    ),
  );
  Widget _result<T>(AsyncSnapshot<T> snapshot, Widget Function(T) content) {
    if (snapshot.connectionState != ConnectionState.done) {
      return const Center(child: CircularProgressIndicator());
    }
    if (snapshot.hasError) {
      return Center(
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              MobileText(
                'Hosted review unavailable. {error}',
                values: {'error': snapshot.error},
                textAlign: TextAlign.center,
                maxLines: 5,
                overflow: TextOverflow.ellipsis,
              ),
              const SizedBox(height: AleraTokens.space12),
              OutlinedButton(
                onPressed: _refresh,
                child: const MobileText('Retry'),
              ),
            ],
          ),
        ),
      );
    }
    final value = snapshot.data;
    return value == null
        ? const Center(child: MobileText('No hosted review response.'))
        : content(value);
  }

  Widget _listContent(BuildContext context, MobileHostedReviewList value) {
    final linked = value.linkedNumber;
    final active = value.activeNumber;
    final reviews = [...value.reviews]
      ..sort((left, right) {
        final a = left.number == active
            ? 0
            : left.sameRepository && left.headBranch == value.branch
            ? 1
            : 2;
        final b = right.number == active
            ? 0
            : right.sameRepository && right.headBranch == value.branch
            ? 1
            : 2;
        return a != b ? a.compareTo(b) : right.number.compareTo(left.number);
      });
    return ListView(
      padding: AleraTokens.contentPadding,
      children: [
        Text(value.repository, style: Theme.of(context).textTheme.titleMedium),
        if (value.branch case final branch?)
          MobileText('Current branch: {branch}', values: {'branch': branch}),
        if (_bindingStale) _bindingNotice(),
        if (_bindingPort != null && value.bindingKnown)
          OutlinedButton.icon(
            onPressed: _bindingEnabled(value)
                ? () => _linkExisting(value)
                : null,
            icon: const Icon(Icons.link),
            label: const MobileText('Link Existing Pull Request'),
          ),
        if (value.detectedNumber case final detected?)
          if (!reviews.any((r) => r.number == detected))
            ListTile(
              leading: const Icon(Icons.merge_type),
              title: MobileText(
                'Current Branch Pull Request #{number}',
                values: {'number': detected},
              ),
              onTap: () => _open(value, detected),
            ),
        if (value.dismissedNumber case final dismissed?)
          if (!reviews.any((r) => r.number == dismissed))
            ListTile(
              title: MobileText(
                'Dismissed Pull Request #{number}',
                values: {'number': dismissed},
              ),
              onTap: () => _open(value, dismissed),
            ),
        if (value.limited)
          const MobileText('Showing up to 30 open pull requests.'),
        if (linked != null && !reviews.any((r) => r.number == linked))
          ListTile(
            leading: const Icon(Icons.link),
            title: MobileText(
              'Linked Pull Request #{number}',
              values: {'number': linked},
            ),
            onTap: () => _open(value, linked),
          ),
        if (reviews.isEmpty)
          const ListTile(title: MobileText('No open pull requests.')),
        for (final review in reviews)
          ListTile(
            leading: Icon(
              review.number == linked ? Icons.link : Icons.merge_type,
            ),
            title: Text('#${review.number} ${review.title}'),
            subtitle: Text(
              [
                _label(context, review.state),
                if (review.number == linked) mobileText(context, 'Linked'),
                if (review.number == value.detectedNumber)
                  mobileText(context, 'Auto-detected'),
                if (review.number == value.dismissedNumber)
                  mobileText(context, 'Dismissed for Workspace'),
                if (review.sameRepository && review.headBranch == value.branch)
                  mobileText(context, 'Current Branch'),
                if (!review.sameRepository) mobileText(context, 'Fork'),
                '${review.headBranch} → ${review.baseBranch}',
              ].join(' · '),
            ),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => _open(value, review.number),
          ),
      ],
    );
  }

  Widget _detailContent(BuildContext context, MobileHostedReviewDetail value) {
    final review = value.review;
    return ListView(
      padding: AleraTokens.contentPadding,
      children: [
        Text(review.title, style: Theme.of(context).textTheme.titleLarge),
        Text('#${review.number} · ${_label(context, review.state)}'),
        if (review.author.isNotEmpty)
          MobileText('Author: {author}', values: {'author': review.author}),
        Text('${review.headBranch} → ${review.baseBranch}'),
        MobileText(
          'Mergeability: {state}',
          values: {'state': _label(context, review.mergeable)},
        ),
        const SizedBox(height: AleraTokens.space8),
        SelectableText(review.url),
        if (_bindingStale) _bindingNotice(),
        if (_selectedList case final snapshot?)
          if (_bindingPort != null && snapshot.bindingKnown)
            OutlinedButton.icon(
              onPressed: _bindingEnabled(snapshot)
                  ? () => _changeBinding(
                      snapshot,
                      review.number,
                      snapshot.activeNumber == review.number,
                    )
                  : null,
              icon: Icon(
                snapshot.activeNumber == review.number
                    ? Icons.link_off
                    : Icons.link,
              ),
              label: MobileText(
                snapshot.activeNumber == review.number
                    ? 'Unlink Pull Request'
                    : 'Link Pull Request',
              ),
            ),
        if ((widget.client.supportsWorkspaceGitHostedReviewContent ||
                _nativeDiffPort != null) &&
            review.baseSha != null)
          Wrap(
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space8,
            children: [
              if (_nativeDiffPort != null &&
                  const {'open', 'draft'}.contains(review.state))
                FilledButton.icon(
                  onPressed: _commentBusy
                      ? null
                      : () => _openNativeDiff(review),
                  icon: _openingNativeDiff
                      ? const SizedBox.square(
                          dimension: 16,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : const Icon(Icons.difference_outlined),
                  label: MobileText(
                    _openingNativeDiff
                        ? 'Opening Native Diff…'
                        : 'Open Native Diff',
                  ),
                ),
              if (widget.client.supportsWorkspaceGitHostedReviewContent &&
                  (review.state == 'open' || review.state == 'draft'))
                OutlinedButton.icon(
                  onPressed: _commentBusy
                      ? null
                      : () => _openContent(review, .comparison),
                  icon: const Icon(Icons.difference_outlined),
                  label: const MobileText('Changed Files'),
                ),
              if (widget.client.supportsWorkspaceGitHostedReviewContent)
                OutlinedButton.icon(
                  onPressed: _commentBusy
                      ? null
                      : () => _openContent(review, .comments),
                  icon: const Icon(Icons.comment_outlined),
                  label: const MobileText('Review Comments'),
                ),
            ],
          ),
        const Divider(),
        MobileText(
          'Description',
          style: Theme.of(context).textTheme.titleMedium,
        ),
        SelectableText(
          value.body.isEmpty
              ? mobileText(context, 'No description.')
              : value.body,
        ),
        if (value.bodyTruncated) const MobileText('Description truncated.'),
        const Divider(),
        MobileText('CI Checks', style: Theme.of(context).textTheme.titleMedium),
        if (value.checks.isEmpty)
          const ListTile(title: MobileText('No CI checks reported.')),
        if (value.checksTruncated)
          const MobileText('Showing up to 100 checks.'),
        for (final check in value.checks)
          ListTile(
            leading: Icon(_checkIcon(check.displayState)),
            title: Text(check.name),
            subtitle: Text(_label(context, check.displayState)),
          ),
      ],
    );
  }

  Widget _contentView(BuildContext context, MobileHostedReviewContent value) {
    final selected = _selectedFile;
    if (selected != null && selected < value.files.length) {
      final file = value.files[selected];
      final patch = file.patch;
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: AleraTokens.contentPadding,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(file.path, style: Theme.of(context).textTheme.titleMedium),
                if (file.previousPath case final previous?)
                  MobileText('Previously: {path}', values: {'path': previous}),
                Text(
                  '${_label(context, file.status)} · +${file.additions} / -${file.deletions}',
                ),
                const MobileText(
                  'GitHub patch preview. The provider may omit content.',
                ),
              ],
            ),
          ),
          Expanded(
            child: patch == null
                ? Center(
                    child: MobileText(
                      file.truncated
                          ? 'Patch preview exceeds the response budget.'
                          : 'No patch supplied by GitHub (binary or omitted content).',
                    ),
                  )
                : MobileGitPatchView(
                    key: ValueKey(file.path),
                    patch: patch,
                    truncated: file.truncated,
                    referenceOnly: true,
                  ),
          ),
        ],
      );
    }
    if (value.kind == .comparison) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: AleraTokens.contentPadding,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                MobileText(
                  '{count} Changed Files',
                  values: {'count': value.files.length},
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                MobileText(
                  'Merge base: {sha}',
                  values: {'sha': value.mergeBaseSha!.substring(0, 12)},
                ),
                const MobileText(
                  'Fixed-commit comparison preview. GitHub may omit or truncate patches.',
                ),
                if (value.limited) const MobileText('Showing up to 300 files.'),
              ],
            ),
          ),
          Expanded(
            child: value.files.isEmpty
                ? const Center(child: MobileText('No changed files reported.'))
                : ListView.builder(
                    itemCount: value.files.length,
                    itemBuilder: (context, index) {
                      final file = value.files[index];
                      return ListTile(
                        leading: const Icon(Icons.description_outlined),
                        title: Text(file.path),
                        subtitle: Text(
                          [
                            _label(context, file.status),
                            '+${file.additions} / -${file.deletions}',
                            if (file.previousPath case final previous?)
                              mobileText(context, 'From {path}', {
                                'path': previous,
                              }),
                            if (file.patch == null)
                              mobileText(context, 'No Patch'),
                            if (file.truncated) mobileText(context, 'Limited'),
                          ].join(' · '),
                        ),
                        trailing: const Icon(Icons.chevron_right),
                        onTap: () => setState(() => _selectedFile = index),
                      );
                    },
                  ),
          ),
        ],
      );
    }
    final actions = _commentActions;
    final pager = _commentPager;
    final remote = pager?.comments ?? value.comments;
    final taskActions = _taskActions;
    final merged = actions?.mergeVisible(remote) ?? remote;
    final all = taskActions?.mergeVisible(merged) ?? merged;
    final filter = _commentFilter;
    final comments = filter == .inline
        ? groupHostedReviewThreads(all)
        : all
              .where((item) => filter == null || item.kind == filter.name)
              .toList();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (actions != null)
          Padding(
            padding: AleraTokens.contentPadding,
            child: FilledButton.icon(
              onPressed: actions.canSubmit && !_commentBusy
                  ? () => _composeComment()
                  : null,
              icon: const Icon(Icons.add_comment_outlined),
              label: const MobileText('New Comment'),
            ),
          ),
        if (actions?.busy == true || taskActions?.busy == true)
          const LinearProgressIndicator(),
        if (taskActions?.needsRefresh == true)
          Padding(
            padding: AleraTokens.contentPadding,
            child: MobileText(
              'Task update not confirmed. Refresh the discussion before changing tasks.',
            ),
          ),
        if (actions?.unconfirmedDraft case final draft?)
          Padding(
            padding: AleraTokens.contentPadding,
            child: ExpansionTile(
              title: const MobileText('Comment delivery not confirmed'),
              subtitle: const MobileText(
                'Refresh and inspect the discussion before sending again.',
              ),
              children: [
                SelectableText(draft),
                TextButton(
                  onPressed: actions!.canAcknowledge
                      ? () => setState(actions.acknowledgeUnconfirmed)
                      : null,
                  child: const MobileText('I Checked the Discussion'),
                ),
              ],
            ),
          ),
        Padding(
          padding: AleraTokens.contentPadding,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              AleraDropdownField<MobileHostedReviewCommentCategory?>(
                key: const ValueKey('review-comment-filter'),
                value: filter,
                tapHeight: AleraTokens.minTapTarget,
                entries: [
                  AleraDropdownFieldEntry(
                    value: null,
                    label: mobileText(context, 'All Comments'),
                  ),
                  for (final category
                      in MobileHostedReviewCommentCategory.values)
                    AleraDropdownFieldEntry(
                      value: category,
                      label: mobileText(context, category.label),
                    ),
                ],
                onChanged: (category) =>
                    setState(() => _commentFilter = category),
              ),
              MobileText(
                '{count} Loaded Comments',
                values: {'count': comments.length},
              ),
              if (pager == null && value.limited)
                const MobileText(
                  'Showing the first 30 entries of each comment category. Update the Host to load more.',
                ),
              if (pager?.capped == true)
                const MobileText(
                  'Reached the 1,500-entry limit for a comment category.',
                ),
              if (pager?.failed.isNotEmpty == true)
                MobileText(
                  'Some comment pages could not be loaded: {categories}. Retry to continue.',
                  values: {
                    'categories': pager!.failed
                        .map((category) => mobileText(context, category.label))
                        .join(', '),
                  },
                ),
              if (pager?.hasMore(filter) == true)
                OutlinedButton.icon(
                  onPressed: pager!.busy || _commentBusy
                      ? null
                      : _loadMoreComments,
                  icon: const Icon(Icons.expand_more),
                  label: MobileText(
                    pager.busy ? 'Loading Comments…' : 'Load More Comments',
                  ),
                ),
            ],
          ),
        ),
        if (pager?.busy == true) const LinearProgressIndicator(),
        Expanded(
          child: comments.isEmpty
              ? const Center(child: MobileText('No review comments reported.'))
              : ListView.builder(
                  key: ValueKey(filter),
                  padding: AleraTokens.contentPadding,
                  itemCount: comments.length,
                  itemBuilder: (context, index) {
                    final comment = comments[index];
                    final label = switch (comment.kind) {
                      'conversation' => 'Conversation',
                      'review' => 'Review Summary',
                      _ => 'Inline Comment',
                    };
                    return Card(
                      key: ValueKey((comment.kind, comment.id)),
                      child: Padding(
                        padding: AleraTokens.contentPadding,
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              '${mobileText(context, label)} · ${comment.author.isEmpty ? mobileText(context, "Unknown Author") : comment.author}',
                              style: Theme.of(context).textTheme.titleSmall,
                            ),
                            if (comment.createdAt.isNotEmpty)
                              Text(comment.createdAt),
                            if (comment.state case final state?)
                              Text(_label(context, state)),
                            if (comment.path case final path?)
                              Text(
                                '$path${comment.line == null ? "" : ":${comment.line}"}',
                              ),
                            if (comment.line == null &&
                                comment.originalLine != null)
                              MobileText(
                                'Original line: {line}',
                                values: {'line': comment.originalLine},
                              ),
                            if (comment.currentFileLocation
                                case final location?)
                              if (widget.onOpenCommentLocation != null)
                                TextButton.icon(
                                  onPressed: _commentBusy
                                      ? null
                                      : () async {
                                          try {
                                            await widget.onOpenCommentLocation!(
                                              location,
                                            );
                                          } on Object catch (error, stack) {
                                            _logger.warning(
                                              'Could not open review location',
                                              error.runtimeType,
                                              stack,
                                            );
                                            if (context.mounted) {
                                              ScaffoldMessenger.of(context)
                                                  .showSnackBar(
                                                    const SnackBar(
                                                      content: MobileText(
                                                        'Could not open review location.',
                                                      ),
                                                    ),
                                                  );
                                            }
                                          }
                                        },
                                  icon: const Icon(Icons.open_in_new),
                                  label: MobileText(
                                    location.line == null
                                        ? 'Open Comment File'
                                        : 'Open Comment Location',
                                  ),
                                ),
                            if (comment.kind == 'inline' &&
                                comment.replyTo == null)
                              MobileText(
                                'Thread #{id}',
                                values: {'id': comment.id},
                              ),
                            if (comment.replyTo case final parent?)
                              MobileText(
                                'Reply to #{id}',
                                values: {'id': parent},
                              ),
                            const SizedBox(height: AleraTokens.space8),
                            MobileHostedReviewTaskBody(
                              body: comment.body,
                              truncated: comment.bodyTruncated,
                              onChanged:
                                  taskActions?.canChange(comment) == true &&
                                      !_commentBusy &&
                                      pager?.busy != true
                                  ? (index, checked) =>
                                        _changeTask(comment, index, checked)
                                  : null,
                            ),
                            if (comment.bodyTruncated)
                              const MobileText('Comment truncated.'),
                            if (actions != null &&
                                comment.kind == 'inline' &&
                                comment.replyTo == null)
                              TextButton.icon(
                                onPressed: actions.canSubmit && !_commentBusy
                                    ? () => _composeComment(parent: comment)
                                    : null,
                                icon: const Icon(Icons.reply),
                                label: const MobileText('Reply'),
                              ),
                          ],
                        ),
                      ),
                    );
                  },
                ),
        ),
      ],
    );
  }

  static String _label(BuildContext context, String value) => mobileText(
    context,
    value
        .split('_')
        .where((word) => word.isNotEmpty)
        .map((word) => word[0].toUpperCase() + word.substring(1).toLowerCase())
        .join(' '),
  );
  static IconData _checkIcon(String state) => switch (state) {
    'SUCCESS' => Icons.check_circle_outline,
    'FAILURE' ||
    'ERROR' ||
    'CANCELLED' ||
    'TIMED_OUT' ||
    'ACTION_REQUIRED' => Icons.error_outline,
    'PENDING' || 'EXPECTED' || 'IN_PROGRESS' || 'QUEUED' => Icons.schedule,
    _ => Icons.info_outline,
  };
}
