import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

/// Exact submitted search, including whitespace, case and path options.
class MobileWorkspaceSearchRecipe {
  const MobileWorkspaceSearchRecipe({
    required this.query,
    required this.caseSensitive,
    this.options = const MobileWorkspaceContentSearchOptions(),
  });

  final String query;
  final bool caseSensitive;
  final MobileWorkspaceContentSearchOptions options;

  bool get valid =>
      query.isNotEmpty &&
      query.length <= 256 &&
      !query.contains('\n') &&
      !query.contains('\r') &&
      !query.contains('\u0000') &&
      options.validPaths;

  bool sameAs(MobileWorkspaceSearchRecipe other) =>
      query == other.query &&
      caseSensitive == other.caseSensitive &&
      options.matchesEcho(other.options.toJson());

  Map<String, Object?> toJson() => {
    'query': query,
    'caseSensitive': caseSensitive,
    'options': options.toJson(),
  };

  static MobileWorkspaceSearchRecipe? tryParse(Object? value) {
    if (value is! Map) return null;
    final query = value['query'];
    final caseSensitive = value['caseSensitive'];
    final raw = value['options'];
    if (query is! String ||
        caseSensitive is! bool ||
        raw is! Map ||
        raw['regex'] is! bool ||
        raw['wholeWord'] is! bool ||
        raw['include'] is! String ||
        raw['exclude'] is! String) {
      return null;
    }
    final recipe = MobileWorkspaceSearchRecipe(
      query: query,
      caseSensitive: caseSensitive,
      options: MobileWorkspaceContentSearchOptions(
        regex: raw['regex'] as bool,
        wholeWord: raw['wholeWord'] as bool,
        include: raw['include'] as String,
        exclude: raw['exclude'] as String,
      ),
    );
    return recipe.valid ? recipe : null;
  }
}

/// Bounded immutable snapshots; favorites are independent of the MRU list.
class MobileWorkspaceSearchHistory {
  MobileWorkspaceSearchHistory({
    Iterable<MobileWorkspaceSearchRecipe> recent = const [],
    Iterable<MobileWorkspaceSearchRecipe> favorites = const [],
  }) : recent = _bounded(recent, recentLimit),
       favorites = _bounded(favorites, favoriteLimit);

  static const recentLimit = 20;
  static const favoriteLimit = 12;

  final List<MobileWorkspaceSearchRecipe> recent;
  final List<MobileWorkspaceSearchRecipe> favorites;

  static List<MobileWorkspaceSearchRecipe> _bounded(
    Iterable<MobileWorkspaceSearchRecipe> items,
    int limit,
  ) {
    final result = <MobileWorkspaceSearchRecipe>[];
    for (final item in items) {
      if (!item.valid || result.any(item.sameAs)) continue;
      result.add(item);
      if (result.length == limit) break;
    }
    return List.unmodifiable(result);
  }

  bool isFavorite(MobileWorkspaceSearchRecipe item) =>
      favorites.any(item.sameAs);

  MobileWorkspaceSearchHistory record(MobileWorkspaceSearchRecipe item) =>
      MobileWorkspaceSearchHistory(
        recent: [item, ...recent],
        favorites: favorites,
      );

  MobileWorkspaceSearchHistory saveFavorite(MobileWorkspaceSearchRecipe item) {
    if (!item.valid || isFavorite(item) || favorites.length >= favoriteLimit) {
      return this;
    }
    return MobileWorkspaceSearchHistory(
      recent: recent,
      favorites: [item, ...favorites],
    );
  }

  MobileWorkspaceSearchHistory removeRecent(MobileWorkspaceSearchRecipe item) =>
      MobileWorkspaceSearchHistory(
        recent: recent.where((entry) => !entry.sameAs(item)),
        favorites: favorites,
      );

  MobileWorkspaceSearchHistory removeFavorite(
    MobileWorkspaceSearchRecipe item,
  ) => MobileWorkspaceSearchHistory(
    recent: recent,
    favorites: favorites.where((entry) => !entry.sameAs(item)),
  );

  MobileWorkspaceSearchHistory clearRecent() =>
      MobileWorkspaceSearchHistory(favorites: favorites);

  Map<String, Object?> toJson() => {
    'version': 1,
    'recent': recent.map((item) => item.toJson()).toList(),
    'favorites': favorites.map((item) => item.toJson()).toList(),
  };

  static MobileWorkspaceSearchHistory fromJson(Object? value) {
    if (value is! Map || value['version'] != 1) {
      return MobileWorkspaceSearchHistory();
    }
    Iterable<MobileWorkspaceSearchRecipe> parse(Object? list) sync* {
      if (list is! List) return;
      for (final value in list) {
        final recipe = MobileWorkspaceSearchRecipe.tryParse(value);
        if (recipe != null) yield recipe;
      }
    }

    return MobileWorkspaceSearchHistory(
      recent: parse(value['recent']),
      favorites: parse(value['favorites']),
    );
  }
}

abstract interface class MobileWorkspaceSearchHistoryRepository {
  Future<MobileWorkspaceSearchHistory> load();

  /// Atomic read-modify-write relative to other local history operations.
  Future<MobileWorkspaceSearchHistory> update(
    MobileWorkspaceSearchHistory Function(MobileWorkspaceSearchHistory) change,
  );
}
