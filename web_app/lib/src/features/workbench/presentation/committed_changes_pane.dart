import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/branch_comparison.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branches.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/changed_file_tree.dart';
import 'package:alera_web/src/features/workbench/presentation/changes_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Everything one commit changed, or one branch since it separated from
/// another: the files, and the changes of one or of all of them.
class const CommittedChangesPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final WorkbenchDocument document,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<CommittedChangesPane> createState() =>
      _CommittedChangesPaneState();
}

class _CommittedChangesPaneState extends ConsumerState<CommittedChangesPane> {
  static const _besideFrom = 620.0;

  late final _store = ref.read(pageStateStoreProvider);
  late final _storeKey = changedFileKey(
    widget.runtimeId,
    widget.workspaceId,
    widget.document,
  );

  /// The file looked at. Empty for all of them, and null for the first one.
  late String? _path = _store.restore(_storeKey, (value) => value as String);
  bool _updating = false;

  void _show(String path) {
    setState(() => _path = path);
    _store.write(_storeKey, path);
  }

  /// Compares the branches again as they are now.
  Future<void> _update(String base, String head) async {
    setState(() => _updating = true);
    try {
      final client = await ref.read(
        hostConnectionProvider(widget.runtimeId).future,
      );
      final names = await ref.refresh(
        branchNamesProvider(widget.runtimeId, widget.workspaceId).future,
      );
      MobileGitSelectedBranch branch(String name) {
        final named = names.refs.where((branch) => branch.name == name);
        final found =
            named.where((branch) => !branch.remote).firstOrNull ??
            named.firstOrNull;
        return .new(name: name, remote: found?.remote ?? false);
      }

      final comparison = await compareBranches(
        client,
        widget.workspaceId,
        base: branch(base),
        head: branch(head),
      );
      if (mounted) widget.onOpen(comparison);
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) setState(() => _updating = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final document = widget.document;
    final files = ref.watch(
      commitFilesProvider(
        widget.runtimeId,
        widget.workspaceId,
        commit: document.commit!,
        baseCommit: document.baseCommit,
      ),
    );
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        _bar(document, files.value),
        if (files.value?.truncated ?? false)
          const Padding(
            padding: EdgeInsets.all(AleraTokens.space8),
            child: Tr('Only the first changed files are shown.'),
          ),
        Expanded(
          child: documentContent(
            files,
            (files) => files.items.isEmpty
                ? AleraEmptyState(
                    message: context.tr('No changes in this comparison.'),
                  )
                : _split(files.items),
          ),
        ),
      ],
    );
  }

  Widget _bar(WorkbenchDocument document, MobileWorkspaceGitComparison? files) {
    final text = Theme.of(context).textTheme;
    final WorkbenchDocument(:comparedBase, :comparedHead) = document;
    return Container(
      height: AleraWebTokens.headerHeight,
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
      decoration: const BoxDecoration(
        border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
      ),
      child: Row(
        spacing: AleraTokens.space8,
        children: [
          const Icon(
            LucideIcons.gitCompareArrows,
            size: AleraTokens.space16,
            color: AleraTokens.foregroundMuted,
          ),
          Expanded(
            child: Text(
              comparedBase != null
                  ? '$comparedBase ... $comparedHead'
                  : context.tr('Commit {id}', {
                      'id': document.commit!.substring(0, 7),
                    }),
              maxLines: 1,
              overflow: .ellipsis,
              style: text.bodyMedium,
            ),
          ),
          if (files != null)
            Text(
              context.tr('{count} files', {
                'count': '${files.items.length}${files.truncated ? '+' : ''}',
              }),
              style: text.bodySmall,
            ),
          if (comparedBase != null)
            OutlinedButton.icon(
              style: OutlinedButton.styleFrom(
                minimumSize: const Size(0, AleraTokens.space32),
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space8,
                ),
              ),
              onPressed: _updating
                  ? null
                  : () => unawaited(_update(comparedBase, comparedHead!)),
              icon: _updating
                  ? const SizedBox.square(
                      dimension: AleraTokens.space16,
                      child: CircularProgressIndicator(
                        strokeWidth: AleraWebTokens.strokeThin,
                      ),
                    )
                  : const Icon(
                      LucideIcons.refreshCw,
                      size: AleraTokens.space16,
                    ),
              label: const Tr('Update Comparison'),
            ),
        ],
      ),
    );
  }

  Widget _split(List<MobileWorkspaceGitChangedFile> files) {
    final document = widget.document;
    final path = _path == ''
        ? ''
        : files.any((file) => file.relativePath == _path)
        ? _path!
        : files.first.relativePath;
    final tree = ChangedFileTree(files: files, selected: path, onSelect: _show);
    final changes = ChangesPane(
      key: ValueKey((document.commit, document.baseCommit, path)),
      runtimeId: widget.runtimeId,
      workspaceId: widget.workspaceId,
      document: .new(
        path: path,
        commit: document.commit,
        baseCommit: document.baseCommit,
      ),
      onOpen: widget.onOpen,
    );
    return LayoutBuilder(
      builder: (context, box) => box.maxWidth < _besideFrom
          ? Column(
              children: [
                SizedBox(
                  height: math.min(220, box.maxHeight * .45),
                  child: tree,
                ),
                const Divider(height: 1, color: AleraTokens.borderSubtle),
                Expanded(child: changes),
              ],
            )
          : Row(
              crossAxisAlignment: .stretch,
              children: [
                SizedBox(width: math.min(310, box.maxWidth * .36), child: tree),
                const VerticalDivider(
                  width: 1,
                  color: AleraTokens.borderSubtle,
                ),
                Expanded(child: changes),
              ],
            ),
    );
  }
}
