import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_browser_search.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_committed_ai_review.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_ai_review_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_changed_file_status_filter.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_revision_patch_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// File changes between two commits reachable from the paired worktree HEAD.
/// When [baseCommit] is null, Git's empty tree is the comparison baseline.
class WorkspaceGitCompareScreen extends ConsumerStatefulWidget {
  const WorkspaceGitCompareScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.baseCommit,
    required this.targetCommit,
    this.includeBranches = false,
    this.selectedTag,
    this.embedded = false,
  });

  final String hostId;
  final String workspaceId;
  final String? baseCommit;
  final String targetCommit;
  final bool includeBranches;
  final MobileGitSelectedTag? selectedTag;

  /// Without a bar of its own, inside of a page that has one.
  final bool embedded;

  @override
  ConsumerState<WorkspaceGitCompareScreen> createState() =>
      _WorkspaceGitCompareScreenState();
}

class _WorkspaceGitCompareScreenState
    extends ConsumerState<WorkspaceGitCompareScreen> {
  static final Logger _logger = Logger('WorkspaceGitCompareScreen');
  late Future<MobileWorkspaceGitComparison> _changes;
  final _search = TextEditingController();
  final _fileSearch = MobileGitChangedFileSearch();
  MobileGitChangedFileStatus _status = MobileGitChangedFileStatus.all;

  @override
  void initState() {
    super.initState();
    _changes = _fetch();
  }

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  Future<MobileWorkspaceGitComparison> _fetch() async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final tag = widget.selectedTag;
      final result = tag != null
          ? await client.compareWorkspaceGitTagCommits(
              workspaceId: widget.workspaceId,
              tag: tag,
              baseCommit: widget.baseCommit,
              targetCommit: widget.targetCommit,
            )
          : widget.includeBranches
          ? await client.compareWorkspaceGitBranchCommits(
              workspaceId: widget.workspaceId,
              baseCommit: widget.baseCommit,
              targetCommit: widget.targetCommit,
            )
          : await client.compareWorkspaceGitCommits(
              workspaceId: widget.workspaceId,
              baseCommit: widget.baseCommit,
              targetCommit: widget.targetCommit,
            );
      if (result.includeBranches != widget.includeBranches ||
          !sameMobileGitTag(widget.selectedTag, result.selectedTag) ||
          result.baseCommit != widget.baseCommit ||
          result.targetCommit.toLowerCase() !=
              widget.targetCommit.toLowerCase()) {
        throw StateError('Git comparison identity changed.');
      }
      return result;
    } on Object catch (error, trace) {
      _logger.warning('Could not read Git commit changes', error, trace);
      rethrow;
    }
  }

  Future<void> _refresh() async {
    final next = _fetch();
    setState(() => _changes = next);
    try {
      await next;
    } on Object {
      // FutureBuilder shows the error and leaves pull-to-refresh available.
    }
  }

  String _shortSha(String? id) => id == null
      ? mobileText(context, '(empty tree)')
      : id.length > 8
      ? id.substring(0, 8)
      : id;

  @override
  Widget build(BuildContext context) => Scaffold(
    primary: !widget.embedded,
    appBar: widget.embedded
        ? null
        : AppBar(
            title: const MobileText('Changed files'),
            actions: <Widget>[
              if (ref
                      .watch(hostConnectionControllerProvider(widget.hostId))
                      .asData
                      ?.value
                      .supportsCommittedAiReview ==
                  true)
                MobileGitAiReviewMenu(
                  onSelected: (kind) => Navigator.of(context).push(
                    MaterialPageRoute<void>(
                      builder: (_) => WorkspaceGitAiReviewScreen(
                        hostId: widget.hostId,
                        selection: MobileCommittedAiReviewSelection(
                          workspaceId: widget.workspaceId,
                          baseCommit: widget.baseCommit?.toLowerCase(),
                          targetCommit: widget.targetCommit.toLowerCase(),
                          includeBranches: widget.includeBranches,
                          selectedTag: widget.selectedTag,
                          kind: kind,
                        ),
                      ),
                    ),
                  ),
                ),
              IconButton(
                tooltip: mobileText(context, 'Refresh Git comparison'),
                onPressed: _refresh,
                icon: const Icon(Icons.refresh),
              ),
            ],
          ),
    body: SafeArea(
      child: FutureBuilder<MobileWorkspaceGitComparison>(
        future: _changes,
        builder: (context, snapshot) {
          if (snapshot.connectionState != ConnectionState.done) {
            return const Center(child: CircularProgressIndicator());
          }
          if (snapshot.hasError) {
            return Center(
              child: Padding(
                padding: AleraTokens.contentPadding,
                child: MobileText(
                  'Cannot compare commits: {error}',
                  values: {'error': snapshot.error},
                ),
              ),
            );
          }
          final comparison = snapshot.data;
          if (comparison == null) {
            return const Center(child: CircularProgressIndicator());
          }
          final files = _fileSearch.filter(
            comparison.items,
            _search.text,
            status: _status,
          );
          final headers = <Widget>[
            Padding(
              padding: AleraTokens.contentPadding,
              child: Text(
                '${_shortSha(comparison.baseCommit)} → ${_shortSha(comparison.targetCommit)}',
                style: Theme.of(context).textTheme.titleSmall,
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: AleraSearchField(
                controller: _search,
                hintText: mobileText(context, 'Search changed files'),
                dense: true,
                onChanged: (_) => setState(() {}),
              ),
            ),
            Padding(
              padding: AleraTokens.contentPadding,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  MobileGitChangedFileStatusFilter(
                    selected: _status,
                    onChanged: (value) => setState(() => _status = value),
                  ),
                  const SizedBox(height: AleraTokens.space8),
                  MobileText(
                    '{count} / {total} loaded files',
                    values: {
                      'count': files.length,
                      'total': comparison.items.length,
                    },
                  ),
                ],
              ),
            ),
            if (comparison.truncated)
              const Padding(
                padding: AleraTokens.contentPadding,
                child: MobileText('Showing the first 200 changed paths.'),
              ),
            if (comparison.items.isEmpty)
              const ListTile(
                leading: Icon(Icons.check_circle_outline),
                title: MobileText('No file changes between commits'),
              ),
            if (comparison.items.isNotEmpty && files.isEmpty)
              const ListTile(title: MobileText('No matching changed files')),
          ];
          return RefreshIndicator(
            onRefresh: _refresh,
            child: ListView.builder(
              physics: const AlwaysScrollableScrollPhysics(),
              itemCount: headers.length + files.length,
              itemBuilder: (context, index) {
                if (index < headers.length) return headers[index];
                final file = files[index - headers.length];
                return ListTile(
                  key: ValueKey<String>('${file.status}:${file.relativePath}'),
                  leading: Icon(_icon(file.status)),
                  title: Text(
                    file.relativePath,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                  subtitle: Text(_label(file)),
                  trailing: const Icon(Icons.chevron_right),
                  onTap: () => Navigator.of(context).push(
                    MaterialPageRoute<void>(
                      builder: (_) => WorkspaceGitRevisionPatchScreen(
                        hostId: widget.hostId,
                        workspaceId: widget.workspaceId,
                        baseCommit: comparison.baseCommit,
                        targetCommit: comparison.targetCommit,
                        relativePath: file.relativePath,
                        includeBranches: widget.includeBranches,
                        selectedTag: widget.selectedTag,
                        changedFiles: comparison.items,
                        changedFilesTruncated: comparison.truncated,
                        initialStatus: _status,
                      ),
                    ),
                  ),
                );
              },
            ),
          );
        },
      ),
    ),
  );

  IconData _icon(String status) => switch (status) {
    'added' => Icons.add_circle_outline,
    'deleted' => Icons.remove_circle_outline,
    'renamed' => Icons.drive_file_rename_outline,
    _ => Icons.difference_outlined,
  };

  String _label(MobileWorkspaceGitChangedFile entry) =>
      entry.status == 'renamed' && entry.oldPath != null
      ? mobileText(context, 'renamed from {path}', {'path': entry.oldPath})
      : mobileText(context, entry.status);
}
