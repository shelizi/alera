import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/workspace_content_search.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Lines that contain [query], under the file they are in.
class const ContentSearchResults({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final String query,
  required final bool caseSensitive,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final matches = ref.watch(
      workspaceContentSearchProvider(
        runtimeId,
        workspaceId,
        query,
        caseSensitive: caseSensitive,
      ),
    );
    if (matches.error case final error? when !matches.isLoading) {
      return AleraEmptyState(message: context.tr(errorText(error)));
    }
    final found = matches.value ?? const ContentSearchMatches();
    if (!found.searching && found.hits.isEmpty) {
      return AleraEmptyState(message: context.tr('No matching text.'));
    }
    final rows = [
      for (final (index, hit) in found.hits.indexed) ...[
        if (index == 0 ||
            found.hits[index - 1].relativePath != hit.relativePath)
          (hit, isHeader: true),
        (hit, isHeader: false),
      ],
    ];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (found.searching) const LinearProgressIndicator(minHeight: 1),
        if (found.limited)
          const Padding(
            padding: EdgeInsets.all(AleraTokens.space8),
            child: Tr('Only the first matches are shown.'),
          ),
        Expanded(
          child: ListView.builder(
            itemCount: rows.length,
            itemBuilder: (context, index) {
              final (hit, :isHeader) = rows[index];
              return isHeader ? _file(context, hit) : _line(context, hit);
            },
          ),
        ),
      ],
    );
  }

  Widget _file(BuildContext context, MobileWorkspaceContentHit hit) => Padding(
    padding: const EdgeInsets.fromLTRB(
      AleraTokens.space12,
      AleraTokens.space8,
      AleraTokens.space12,
      0,
    ),
    child: PathDraggable(
      path: hit.relativePath,
      child: Text(
        hit.relativePath,
        style: Theme.of(context).textTheme.labelMedium
            ?.copyWith(color: AleraTokens.foregroundMuted),
      ),
    ),
  );

  Widget _line(BuildContext context, MobileWorkspaceContentHit hit) => InkWell(
    onTap: () => onOpen(.new(path: hit.relativePath, line: hit.line)),
    child: Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: AleraTokens.space4,
      ),
      child: Text.rich(
        TextSpan(
          children: [
            TextSpan(
              text: '${hit.line}  ',
              style: const TextStyle(color: AleraTokens.foregroundFaint),
            ),
            TextSpan(text: hit.before.trimLeft()),
            TextSpan(
              text: hit.matched,
              style: const TextStyle(
                backgroundColor: AleraTokens.accentSubtle,
                fontWeight: .bold,
              ),
            ),
            TextSpan(text: hit.after),
          ],
        ),
        maxLines: 2,
        overflow: .ellipsis,
        style: AleraTokens.monoStyle,
      ),
    ),
  );
}
