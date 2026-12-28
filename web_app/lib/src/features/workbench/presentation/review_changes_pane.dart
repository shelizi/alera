import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/application/hosted_reviews.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/changed_file_tree.dart';
import 'package:alera_web/src/features/workbench/presentation/changes_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/files_beside_changes.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// What a pull request changes, as GitHub shows it.
class const ReviewChangesPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final WorkbenchDocument document,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<ReviewChangesPane> createState() => _ReviewChangesPaneState();
}

class _ReviewChangesPaneState extends ConsumerState<ReviewChangesPane> {
  /// Empty for all files, and null for the first one.
  String? _path;

  @override
  Widget build(BuildContext context) {
    final number = widget.document.review!;
    final changes = hostedReviewContentProvider(
      widget.runtimeId,
      widget.workspaceId,
      number,
      .comparison,
    );
    return documentContent(ref.watch(changes), (content) {
      final files = content.files;
      if (files.isEmpty) {
        return AleraEmptyState(
          message: context.tr('No changes in this comparison.'),
        );
      }
      final path = _path == ''
          ? ''
          : files.any((file) => file.path == _path)
          ? _path!
          : files.first.path;
      final shown = [
        for (final file in files)
          if (path.isEmpty || file.path == path)
            (
              path: file.path,
              patch: file.patch ?? '',
              truncated: file.truncated,
            ),
      ];
      final hidden =
          path.isNotEmpty &&
          files.any((file) => file.path == path && file.patch == null);
      return Column(
        crossAxisAlignment: .stretch,
        children: [
          if (content.limited)
            const Padding(
              padding: EdgeInsets.all(AleraTokens.space8),
              child: Tr('Only the first changed files are shown.'),
            ),
          Expanded(
            child: FilesBesideChanges(
              files: ChangedFileTree(
                files: [
                  for (final file in files)
                    .new(
                      relativePath: file.path,
                      status: file.status == 'removed'
                          ? 'deleted'
                          : file.status,
                    ),
                ],
                selected: path,
                onSelect: (path) => setState(() => _path = path),
              ),
              changes: hidden
                  ? AleraEmptyState(
                      message: context.tr(
                        'GitHub does not send the changes of this file. It may be binary or too large.',
                      ),
                    )
                  : ChangesPane(
                      key: ValueKey(path),
                      runtimeId: widget.runtimeId,
                      workspaceId: widget.workspaceId,
                      document: .new(path: path, review: number),
                      patches: (files: shown, total: shown.length),
                      onRefresh: () => ref.invalidate(changes),
                      onOpen: widget.onOpen,
                    ),
            ),
          ),
        ],
      );
    });
  }
}
