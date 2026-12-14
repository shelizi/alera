import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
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
    setState(() {
      if (_selectedList case final snapshot?) {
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

  void _backToList() {
    setState(() {
      _selectedList = null;
      _selectedNumber = null;
      _detail = null;
    });
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: _detail == null,
    onPopInvokedWithResult: (didPop, _) {
      if (!didPop && _detail != null) _backToList();
    },
    child: Scaffold(
      appBar: AppBar(
        leading: _detail == null ? null : BackButton(onPressed: _backToList),
        title: Text(
          _selectedNumber == null
              ? 'Pull Requests'
              : 'Pull Request #$_selectedNumber',
        ),
        actions: [
          IconButton(
            tooltip: 'Refresh Pull Requests',
            onPressed: _refresh,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: _detail != null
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
