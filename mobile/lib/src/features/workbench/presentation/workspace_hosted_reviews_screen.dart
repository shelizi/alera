import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_hosted_review_comment_actions.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_hosted_review_comment_dialog.dart';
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
        appBar: AppBar(title: const Text('Pull Requests')),
        body: Center(
          child: Text(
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
    );
  }
}

/// Scoped to one live connection; discarded if the Host is replaced.
class MobileHostedReviewBrowser extends StatefulWidget {
  const MobileHostedReviewBrowser({
    super.key,
    required this.client,
    required this.workspaceId,
  });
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
  bool _composingComment = false;
  bool get _commentBusy =>
      _composingComment || (_commentActions?.busy ?? false);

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
    _list = _logged(widget.client.hostedReviews(widget.workspaceId));
  }

  void _refresh() {
    if (_commentBusy) return;
    setState(() {
      if (_contentKind case final kind?) {
        _selectedFile = null;
        _content = _loadContent(_contentReview!, kind);
      } else if (_selectedList case final snapshot?) {
        _detail = _logged(
          widget.client.hostedReviewDetail(snapshot, _selectedNumber!),
        );
      } else {
        _list = _logged(widget.client.hostedReviews(widget.workspaceId));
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
        final client = widget.client;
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
    final owner = _commentActions;
    final wasUnconfirmed = owner?.unconfirmedDraft != null;
    final value = await _logged(
      widget.client.hostedReviewContent(_selectedList!, review, kind),
    );
    if (kind == .comments &&
        wasUnconfirmed &&
        identical(owner, _commentActions)) {
      owner?.discussionRefreshed();
    }
    return value;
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
            content: Text(
              'Comment submitted to ${actions.snapshot.repository} #${actions.review.number}',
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
            content: Text(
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
      _selectedList = null;
      _selectedNumber = null;
      _detail = null;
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
        title: Text(
          _contentKind == .comments
              ? 'Review Comments'
              : _contentKind == .comparison
              ? 'PR Comparison'
              : _selectedNumber == null
              ? 'Pull Requests'
              : 'Pull Request #$_selectedNumber',
        ),
        actions: [
          IconButton(
            tooltip: 'Refresh Pull Requests',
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
              Text(
                'Hosted review unavailable. ${snapshot.error}',
                textAlign: TextAlign.center,
                maxLines: 5,
                overflow: TextOverflow.ellipsis,
              ),
              const SizedBox(height: AleraTokens.space12),
              OutlinedButton(onPressed: _refresh, child: const Text('Retry')),
            ],
          ),
        ),
      );
    }
    final value = snapshot.data;
    return value == null
        ? const Center(child: Text('No hosted review response.'))
        : content(value);
  }

  Widget _listContent(BuildContext context, MobileHostedReviewList value) {
    final linked = value.linkedNumber;
    final reviews = [...value.reviews]
      ..sort((left, right) {
        final a = left.number == linked
            ? 0
            : left.sameRepository && left.headBranch == value.branch
            ? 1
            : 2;
        final b = right.number == linked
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
        if (value.branch case final branch?) Text('Current branch: $branch'),
        if (value.limited) const Text('Showing up to 30 open pull requests.'),
        if (linked != null && !reviews.any((r) => r.number == linked))
          ListTile(
            leading: const Icon(Icons.link),
            title: Text('Linked Pull Request #$linked'),
            onTap: () => _open(value, linked),
          ),
        if (reviews.isEmpty)
          const ListTile(title: Text('No open pull requests.')),
        for (final review in reviews)
          ListTile(
            leading: Icon(
              review.number == linked ? Icons.link : Icons.merge_type,
            ),
            title: Text('#${review.number} ${review.title}'),
            subtitle: Text(
              [
                _label(review.state),
                if (review.number == linked) 'Linked',
                if (review.sameRepository && review.headBranch == value.branch)
                  'Current Branch',
                if (!review.sameRepository) 'Fork',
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
        Text('#${review.number} · ${_label(review.state)}'),
        if (review.author.isNotEmpty) Text('Author: ${review.author}'),
        Text('${review.headBranch} → ${review.baseBranch}'),
        Text('Mergeability: ${_label(review.mergeable)}'),
        const SizedBox(height: AleraTokens.space8),
        SelectableText(review.url),
        if (widget.client.supportsWorkspaceGitHostedReviewContent &&
            review.baseSha != null)
          Wrap(
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space8,
            children: [
              if (review.state == 'open' || review.state == 'draft')
                OutlinedButton.icon(
                  onPressed: () => _openContent(review, .comparison),
                  icon: const Icon(Icons.difference_outlined),
                  label: const Text('Changed Files'),
                ),
              OutlinedButton.icon(
                onPressed: () => _openContent(review, .comments),
                icon: const Icon(Icons.comment_outlined),
                label: const Text('Review Comments'),
              ),
            ],
          ),
        const Divider(),
        Text('Description', style: Theme.of(context).textTheme.titleMedium),
        SelectableText(value.body.isEmpty ? 'No description.' : value.body),
        if (value.bodyTruncated) const Text('Description truncated.'),
        const Divider(),
        Text('CI Checks', style: Theme.of(context).textTheme.titleMedium),
        if (value.checks.isEmpty)
          const ListTile(title: Text('No CI checks reported.')),
        if (value.checksTruncated) const Text('Showing up to 100 checks.'),
        for (final check in value.checks)
          ListTile(
            leading: Icon(_checkIcon(check.displayState)),
            title: Text(check.name),
            subtitle: Text(_label(check.displayState)),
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
                  Text('Previously: $previous'),
                Text(
                  '${_label(file.status)} · +${file.additions} / -${file.deletions}',
                ),
                const Text(
                  'GitHub patch preview. The provider may omit content.',
                ),
              ],
            ),
          ),
          Expanded(
            child: patch == null
                ? Center(
                    child: Text(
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
                Text(
                  '${value.files.length} Changed Files',
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                Text('Merge base: ${value.mergeBaseSha!.substring(0, 12)}'),
                const Text(
                  'Fixed-commit comparison preview. GitHub may omit or truncate patches.',
                ),
                if (value.limited) const Text('Showing up to 300 files.'),
              ],
            ),
          ),
          Expanded(
            child: value.files.isEmpty
                ? const Center(child: Text('No changed files reported.'))
                : ListView.builder(
                    itemCount: value.files.length,
                    itemBuilder: (context, index) {
                      final file = value.files[index];
                      return ListTile(
                        leading: const Icon(Icons.description_outlined),
                        title: Text(file.path),
                        subtitle: Text(
                          [
                            _label(file.status),
                            '+${file.additions} / -${file.deletions}',
                            if (file.previousPath case final previous?)
                              'From $previous',
                            if (file.patch == null) 'No Patch',
                            if (file.truncated) 'Limited',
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
    final comments = actions?.mergeVisible(value.comments) ?? value.comments;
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
              label: const Text('New Comment'),
            ),
          ),
        if (actions?.busy == true) const LinearProgressIndicator(),
        if (actions?.unconfirmedDraft case final draft?)
          Padding(
            padding: AleraTokens.contentPadding,
            child: ExpansionTile(
              title: const Text('Comment delivery not confirmed'),
              subtitle: const Text(
                'Refresh and inspect the discussion before sending again.',
              ),
              children: [
                SelectableText(draft),
                TextButton(
                  onPressed: actions!.canAcknowledge
                      ? () => setState(actions.acknowledgeUnconfirmed)
                      : null,
                  child: const Text('I Checked the Discussion'),
                ),
              ],
            ),
          ),
        if (value.limited)
          const Padding(
            padding: AleraTokens.contentPadding,
            child: Text(
              'Showing the first 30 entries of each comment category.',
            ),
          ),
        Expanded(
          child: comments.isEmpty
              ? const Center(child: Text('No review comments reported.'))
              : ListView.builder(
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
                      child: Padding(
                        padding: AleraTokens.contentPadding,
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              '$label · ${comment.author.isEmpty ? "Unknown Author" : comment.author}',
                              style: Theme.of(context).textTheme.titleSmall,
                            ),
                            if (comment.createdAt.isNotEmpty)
                              Text(comment.createdAt),
                            if (comment.state case final state?)
                              Text(_label(state)),
                            if (comment.path case final path?)
                              Text(
                                '$path${comment.line == null ? "" : ":${comment.line}"}',
                              ),
                            if (comment.line == null &&
                                comment.originalLine != null)
                              Text('Original line: ${comment.originalLine}'),
                            if (comment.replyTo case final parent?)
                              Text('Reply to #$parent'),
                            const SizedBox(height: AleraTokens.space8),
                            SelectableText(
                              comment.body.isEmpty
                                  ? 'No comment body.'
                                  : comment.body,
                            ),
                            if (comment.bodyTruncated)
                              const Text('Comment truncated.'),
                            if (actions != null &&
                                comment.kind == 'inline' &&
                                comment.replyTo == null)
                              TextButton.icon(
                                onPressed: actions.canSubmit && !_commentBusy
                                    ? () => _composeComment(parent: comment)
                                    : null,
                                icon: const Icon(Icons.reply),
                                label: const Text('Reply'),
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

  static String _label(String value) => value
      .split('_')
      .where((word) => word.isNotEmpty)
      .map((word) => word[0].toUpperCase() + word.substring(1).toLowerCase())
      .join(' ');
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
