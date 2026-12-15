import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_search_history.dart';
import 'package:flutter/material.dart';
import 'package:logging/logging.dart';

final _logger = Logger('MobileWorkspaceSearchHistory');

/// Edits are serialized by the repository. This route owns only the current
/// immutable display snapshot; closing it cannot discard an in-flight write.
Future<MobileWorkspaceSearchRecipe?> showWorkspaceSearchHistorySheet(
  BuildContext context, {
  required MobileWorkspaceSearchHistoryRepository repository,
  required MobileWorkspaceSearchHistory initial,
  required MobileWorkspaceSearchRecipe? current,
  required bool supportsAdvanced,
}) {
  var history = initial;
  var busy = false;
  return showModalBottomSheet<MobileWorkspaceSearchRecipe>(
    context: context,
    showDragHandle: true,
    isScrollControlled: true,
    useSafeArea: true,
    builder: (context) => StatefulBuilder(
      builder: (context, setSheetState) {
        Future<void> update(
          MobileWorkspaceSearchHistory Function(MobileWorkspaceSearchHistory)
          change,
        ) async {
          if (busy) return;
          setSheetState(() => busy = true);
          try {
            final next = await repository.update(change);
            if (context.mounted) setSheetState(() => history = next);
          } on Object catch (error) {
            // Never write the query, paths or storage payload into diagnostics.
            _logger.warning(
              'Search history update failed: ${error.runtimeType}',
            );
            if (context.mounted) {
              ScaffoldMessenger.of(context).showSnackBar(
                const SnackBar(
                  content: MobileText('Could not update local search history.'),
                ),
              );
            }
          } finally {
            if (context.mounted) setSheetState(() => busy = false);
          }
        }

        Future<void> clear(bool all) async {
          final confirmed = await showDialog<bool>(
            context: context,
            builder: (dialogContext) => AlertDialog(
              title: MobileText(
                all ? 'Clear all saved searches?' : 'Clear recent searches?',
              ),
              content: MobileText(
                all
                    ? 'Remove recent and favorite queries from this workspace on this device.'
                    : 'Favorite queries will be kept.',
              ),
              actions: [
                TextButton(
                  onPressed: () => Navigator.of(dialogContext).pop(false),
                  child: const MobileText('Cancel'),
                ),
                TextButton(
                  onPressed: () => Navigator.of(dialogContext).pop(true),
                  child: const MobileText('Clear'),
                ),
              ],
            ),
          );
          if (confirmed == true && context.mounted) {
            await update(
              (state) =>
                  all ? MobileWorkspaceSearchHistory() : state.clearRecent(),
            );
          }
        }

        Widget recipeTile(
          MobileWorkspaceSearchRecipe recipe, {
          required bool favorite,
        }) {
          final supported = supportsAdvanced || recipe.options.isDefault;
          final pinned = history.isFavorite(recipe);
          final details = [
            if (recipe.caseSensitive) mobileText(context, 'Match case'),
            if (recipe.options.regex) mobileText(context, 'Regex'),
            if (recipe.options.wholeWord) mobileText(context, 'Whole word'),
            if (recipe.options.include.isNotEmpty)
              mobileText(context, 'Include: {paths}', {
                'paths': recipe.options.include,
              }),
            if (recipe.options.exclude.isNotEmpty)
              mobileText(context, 'Exclude: {paths}', {
                'paths': recipe.options.exclude,
              }),
            if (!supported) mobileText(context, 'Requires an updated host'),
          ].join(' · ');
          return ListTile(
            dense: true,
            enabled: !busy && supported,
            title: Text(
              recipe.query,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: details.isEmpty
                ? null
                : Text(details, maxLines: 2, overflow: TextOverflow.ellipsis),
            onTap: !busy && supported
                ? () => Navigator.of(context).pop(recipe)
                : null,
            trailing: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (!favorite)
                  IconButton(
                    tooltip: mobileText(
                      context,
                      pinned ? 'Remove favorite' : 'Save favorite',
                    ),
                    icon: Icon(pinned ? Icons.star : Icons.star_border),
                    onPressed:
                        busy ||
                            (!pinned &&
                                history.favorites.length >=
                                    MobileWorkspaceSearchHistory.favoriteLimit)
                        ? null
                        : () => update(
                            (state) => pinned
                                ? state.removeFavorite(recipe)
                                : state.saveFavorite(recipe),
                          ),
                  ),
                IconButton(
                  tooltip: mobileText(
                    context,
                    favorite ? 'Remove favorite' : 'Remove recent search',
                  ),
                  icon: const Icon(Icons.close),
                  onPressed: busy
                      ? null
                      : () => update(
                          (state) => favorite
                              ? state.removeFavorite(recipe)
                              : state.removeRecent(recipe),
                        ),
                ),
              ],
            ),
          );
        }

        return SafeArea(
          top: false,
          child: SizedBox(
            height: MediaQuery.sizeOf(context).height * 0.68,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 16),
                  child: Row(
                    children: [
                      Expanded(
                        child: MobileText(
                          'Search history',
                          style: Theme.of(context).textTheme.titleLarge,
                        ),
                      ),
                      PopupMenuButton<String>(
                        tooltip: mobileText(context, 'Manage search history'),
                        enabled:
                            !busy &&
                            (history.recent.isNotEmpty ||
                                history.favorites.isNotEmpty),
                        onSelected: (value) => clear(value == 'all'),
                        itemBuilder: (_) => [
                          if (history.recent.isNotEmpty)
                            const PopupMenuItem(
                              value: 'recent',
                              child: MobileText('Clear recent searches'),
                            ),
                          const PopupMenuItem(
                            value: 'all',
                            child: MobileText('Clear all saved searches'),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
                const Padding(
                  padding: EdgeInsets.symmetric(horizontal: 16, vertical: 4),
                  child: MobileText(
                    'Stored only on this device. Select a query to restore its search options.',
                  ),
                ),
                if (current != null && current.valid)
                  Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 16),
                    child: OutlinedButton.icon(
                      onPressed:
                          busy ||
                              history.isFavorite(current) ||
                              history.favorites.length >=
                                  MobileWorkspaceSearchHistory.favoriteLimit
                          ? null
                          : () =>
                                update((state) => state.saveFavorite(current)),
                      icon: const Icon(Icons.star_border),
                      label: MobileText(
                        history.isFavorite(current)
                            ? 'Current query saved'
                            : 'Save current query',
                      ),
                    ),
                  ),
                if (busy) const LinearProgressIndicator(),
                Expanded(
                  child: ListView(
                    children: [
                      const Padding(
                        padding: EdgeInsets.fromLTRB(16, 12, 16, 4),
                        child: MobileText('Favorites'),
                      ),
                      if (history.favorites.isEmpty)
                        const ListTile(
                          dense: true,
                          title: MobileText('No favorites'),
                        ),
                      for (final recipe in history.favorites)
                        recipeTile(recipe, favorite: true),
                      const Divider(),
                      const Padding(
                        padding: EdgeInsets.fromLTRB(16, 8, 16, 4),
                        child: MobileText('Recent searches'),
                      ),
                      if (history.recent.isEmpty)
                        const ListTile(
                          dense: true,
                          title: MobileText('No recent searches'),
                        ),
                      for (final recipe in history.recent)
                        recipeTile(recipe, favorite: false),
                    ],
                  ),
                ),
              ],
            ),
          ),
        );
      },
    ),
  );
}
