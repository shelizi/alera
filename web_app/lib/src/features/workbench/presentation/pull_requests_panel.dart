import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/hosted_reviews.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Pull requests of the workspace's repository, the one of its branch first.
class const PullRequestsPanel({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<Uri> onOpenLink,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<PullRequestsPanel> createState() => _PullRequestsPanelState();
}

class _PullRequestsPanelState extends ConsumerState<PullRequestsPanel> {
  int? _chosen;

  HostedReviewsProvider get _provider =>
      hostedReviewsProvider(widget.runtimeId, widget.workspaceId);

  @override
  Widget build(BuildContext context) {
    final reviews = ref.watch(_provider);
    final chosen = _chosen;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const EdgeInsets.only(left: AleraTokens.space12),
          child: Row(
            children: [
              if (chosen != null)
                IconAction(
                  tooltip: 'All Pull Requests',
                  icon: LucideIcons.arrowLeft,
                  onPressed: () => setState(() => _chosen = null),
                ),
              Expanded(
                child: Text(
                  chosen != null
                      ? context.tr('Pull request #{number}', {'number': chosen})
                      : reviews.value?.repository ??
                            context.tr('Pull requests'),
                  overflow: .ellipsis,
                ),
              ),
              IconAction(
                tooltip: 'Refresh Pull Requests',
                icon: LucideIcons.refreshCw,
                onPressed: () => ref.invalidate(_provider),
              ),
            ],
          ),
        ),
        SizedBox(
          height: 1,
          child: reviews.isLoading && reviews.hasValue
              ? const LinearProgressIndicator()
              : const Divider(),
        ),
        Expanded(
          child: switch (reviews) {
            AsyncValue(isLoading: false, error: final error?) =>
              AleraEmptyState(message: context.tr(errorText(error))),
            AsyncValue(value: final list?) =>
              chosen == null ? _list(list) : _detail(chosen),
            _ => const Center(child: CircularProgressIndicator()),
          },
        ),
      ],
    );
  }

  Widget _list(MobileHostedReviewList list) {
    if (list.reviews.isEmpty) {
      return AleraEmptyState(message: context.tr('No open pull requests.'));
    }
    final active = list.activeNumber;
    final rows = [
      ...list.reviews.where((review) => review.number == active),
      ...list.reviews.where((review) => review.number != active),
    ];
    return ListView.builder(
      itemCount: rows.length,
      itemBuilder: (_, index) {
        final review = rows[index];
        return ListTile(
          key: ValueKey(review.number),
          dense: true,
          contentPadding: const EdgeInsets.symmetric(
            horizontal: AleraTokens.space12,
          ),
          horizontalTitleGap: AleraTokens.space8,
          minLeadingWidth: AleraTokens.space16,
          leading: _icon(review.state),
          title: Text(review.title, maxLines: 2, overflow: .ellipsis),
          subtitle: Text(
            [
              '#${review.number}',
              review.author,
              if (review.number == active)
                context.tr('this branch')
              else
                review.headBranch,
            ].join(' - '),
            overflow: .ellipsis,
          ),
          onTap: () => setState(() => _chosen = review.number),
        );
      },
    );
  }

  Widget _detail(int number) {
    final detail = ref.watch(
      hostedReviewDetailProvider(widget.runtimeId, widget.workspaceId, number),
    );
    if (detail.error case final error? when !detail.isLoading) {
      return AleraEmptyState(message: context.tr(errorText(error)));
    }
    final value = detail.value;
    if (value == null) return const Center(child: CircularProgressIndicator());
    final review = value.review;
    final text = Theme.of(context).textTheme;
    return ListView(
      padding: const EdgeInsets.all(AleraTokens.space12),
      children: [
        Row(
          crossAxisAlignment: .start,
          spacing: AleraTokens.space8,
          children: [
            _icon(review.state),
            Expanded(
              child: SelectableText(review.title, style: text.titleSmall),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.space8),
        Text(
          context.tr('{author} wants to merge {headBranch} into {baseBranch}', {
            'author': review.author,
            'headBranch': review.headBranch,
            'baseBranch': review.baseBranch,
          }),
          style: text.bodySmall,
        ),
        if (review.mergeable == 'conflicting')
          Tr(
            'This branch has conflicts.',
            style: text.bodySmall?.copyWith(color: AleraTokens.warning),
          ),
        const SizedBox(height: AleraTokens.space12),
        Align(
          alignment: .centerLeft,
          child: OutlinedButton.icon(
            onPressed: () => widget.onOpenLink(.parse(review.url)),
            icon: const Icon(
              LucideIcons.externalLink,
              size: AleraTokens.space16,
            ),
            label: const Tr('Open on GitHub'),
          ),
        ),
        if (value.checks.isNotEmpty) ...[
          const SizedBox(height: AleraTokens.space16),
          Tr('Checks', style: text.labelLarge),
          const SizedBox(height: AleraTokens.space4),
          for (final check in value.checks)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: AleraTokens.space2),
              child: Row(
                spacing: AleraTokens.space8,
                children: [
                  _checkIcon(check),
                  Expanded(
                    child: Text(
                      check.name,
                      overflow: .ellipsis,
                      style: text.bodySmall,
                    ),
                  ),
                  Tr(
                    check.displayState.toLowerCase().replaceAll('_', ' '),
                    style: text.labelSmall,
                  ),
                ],
              ),
            ),
          if (value.checksTruncated)
            Tr('Only the first checks are shown.', style: text.labelSmall),
        ],
        if (value.body.isNotEmpty) ...[
          const SizedBox(height: AleraTokens.space16),
          Tr('Description', style: text.labelLarge),
          const SizedBox(height: AleraTokens.space4),
          SelectableText(value.body, style: text.bodySmall),
          if (value.bodyTruncated)
            Tr('The rest is on GitHub.', style: text.labelSmall),
        ],
      ],
    );
  }

  Widget _icon(String state) => Icon(
    switch (state) {
      'draft' => LucideIcons.gitPullRequestDraft,
      'merged' => LucideIcons.gitMerge,
      'closed' => LucideIcons.gitPullRequestClosed,
      _ => LucideIcons.gitPullRequest,
    },
    size: AleraTokens.space16,
    color: state == 'open' ? AleraTokens.success : AleraTokens.foregroundMuted,
  );

  Widget _checkIcon(MobileHostedReviewCheck check) {
    final (icon, color) = switch (check.displayState.toLowerCase()) {
      'success' => (LucideIcons.circleCheck, AleraTokens.success),
      'failure' ||
      'error' ||
      'timed_out' ||
      'startup_failure' => (LucideIcons.circleX, AleraTokens.error),
      'neutral' ||
      'skipped' ||
      'cancelled' ||
      'stale' => (LucideIcons.circleMinus, AleraTokens.foregroundMuted),
      _ => (LucideIcons.circleDashed, AleraTokens.warning),
    };
    return Icon(icon, size: AleraTokens.iconSm, color: color);
  }
}
