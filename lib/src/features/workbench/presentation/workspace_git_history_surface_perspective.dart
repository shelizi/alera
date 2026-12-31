part of 'workspace_git_history_surface.dart';

extension _WorkspaceGitHistoryPerspective on _WorkspaceGitHistorySurfaceState {
  Future<void> _loadBranchPerspectives() async {
    final generation = ++_branchDiscoveryGeneration;
    final tabId = widget.tab.id;
    final path = _sourceControlScope.path;
    bool isCurrent() =>
        mounted &&
        generation == _branchDiscoveryGeneration &&
        tabId == widget.tab.id &&
        path == _sourceControlScope.path;
    try {
      final backend = ref.read(gitBackendProvider);
      final currentBranch = await backend.currentBranch(path);
      if (!isCurrent()) return;
      final branches = await backend.listBranches(path);
      if (!isCurrent()) return;
      final selectedBranchRef = _selectedRef == _headRef ? null : _selectedRef;
      final currentBranchRef = currentBranch == _headRef ? null : currentBranch;
      final mergedTargetRef = _mergedIntoRef == _headRef
          ? null
          : _mergedIntoRef;
      final values = <String>{
        ...branches,
        ?currentBranchRef,
        ?selectedBranchRef,
        ?mergedTargetRef,
      }.toList()..sort();
      _setSurfaceState(() {
        _currentBranch = currentBranch;
        _branches = values;
      });
    } catch (_) {
      // History remains usable even if branch discovery is unavailable.
    }
  }

  String get _perspectiveLabel {
    if (_favoritesOnly) return 'Favorite Branches';
    if (_allBranches) return 'All Branches';
    if (_selectedRef == _headRef) return _headRef;
    return _selectedRef ?? _currentBranch ?? 'Current Branch';
  }

  Future<void> _setPerspective(String value) async {
    final favoritesOnly = value == _favoritesPerspective;
    final allBranches = favoritesOnly || value == _allBranchesPerspective;
    final selectedRef = allBranches
        ? null
        : value == _headPerspective
        ? _headRef
        : value == _currentBranch
        ? null
        : value;
    if (allBranches == _allBranches &&
        selectedRef == _selectedRef &&
        favoritesOnly == _favoritesOnly) {
      return;
    }

    final generation = ++_perspectiveSelectionGeneration;
    final tabId = widget.tab.id;
    final path = _sourceControlScope.path;
    bool isCurrent() =>
        mounted &&
        generation == _perspectiveSelectionGeneration &&
        tabId == widget.tab.id &&
        path == _sourceControlScope.path;
    ++_mergedBranchRefreshGeneration;
    _setSurfaceState(() {
      _allBranches = allBranches;
      _favoritesOnly = favoritesOnly;
      _selectedRef = selectedRef;
      _resetHistoryForReload();
    });
    // Queue durable intent before doing any potentially slow Git work.
    unawaited(
      _persistPerspective(
        tabId: tabId,
        allBranches: allBranches,
        favoritesOnly: favoritesOnly,
        selectedRef: selectedRef,
      ),
    );
    // Reuse in-flight branch discovery so the latest selection gets the
    // current inventory, without starting a second history load.
    final discovery = _branchDiscovery;
    if (discovery != null) await discovery;
    if (!isCurrent()) return;
    await _refreshMergedBranchState();
    if (!isCurrent()) return;
    await _reload();
  }

  Future<void> _persistPerspective({
    required String tabId,
    required bool allBranches,
    required bool favoritesOnly,
    required String? selectedRef,
  }) async {
    if (_reviewing) return;
    try {
      await ref
          .read(workbenchControllerProvider.notifier)
          .setGitHistoryAllBranches(
            tabId: tabId,
            allBranches: allBranches,
            favoritesOnly: favoritesOnly,
            selectedRef: selectedRef,
          );
    } catch (_) {
      // Persistence failures only lose the saved preference; the current
      // view already switched and stays correct for this session.
    }
  }

  Widget _buildBranchPerspectiveMenu(ThemeData theme) {
    return _GitHistoryBranchPerspectiveMenu(
      label: _perspectiveLabel,
      branches: favoriteBranchesFirst(_branches, _favoriteBranches),
      favoriteBranches: _favoriteBranches,
      favoritesOnly: _favoritesOnly,
      onToggleFavorite: _toggleFavorite,
      currentBranch: _currentBranch,
      allBranches: _allBranches,
      selectedRef: _selectedRef,
      onSelected: (value) => unawaited(_setPerspective(value)),
    );
  }
}

class _GitHistoryBranchPerspectiveMenu extends StatefulWidget {
  const _GitHistoryBranchPerspectiveMenu({
    required this.label,
    required this.branches,
    required this.favoriteBranches,
    required this.favoritesOnly,
    required this.onToggleFavorite,
    required this.currentBranch,
    required this.allBranches,
    required this.selectedRef,
    required this.onSelected,
  });

  final String label;
  final List<String> branches;
  final Set<String> favoriteBranches;
  final bool favoritesOnly;
  final ValueChanged<String> onToggleFavorite;
  final String? currentBranch;
  final bool allBranches;
  final String? selectedRef;
  final ValueChanged<String> onSelected;

  @override
  State<_GitHistoryBranchPerspectiveMenu> createState() =>
      _GitHistoryBranchPerspectiveMenuState();
}

class _GitHistoryBranchPerspectiveMenuState
    extends State<_GitHistoryBranchPerspectiveMenu> {
  static const ButtonStyle _compactMenuStyle = ButtonStyle(
    minimumSize: WidgetStatePropertyAll(Size(0, 32)),
    maximumSize: WidgetStatePropertyAll(Size.fromHeight(32)),
    padding: WidgetStatePropertyAll(
      EdgeInsets.symmetric(horizontal: AleraTokens.space8),
    ),
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
  );
  final MenuController _menuController = MenuController();
  final TextEditingController _searchController = TextEditingController();
  final FocusNode _searchFocusNode = FocusNode();
  String _query = '';

  @override
  void dispose() {
    _searchController.dispose();
    _searchFocusNode.dispose();
    super.dispose();
  }

  void _open() {
    _searchController.clear();
    if (_query.isNotEmpty) setState(() => _query = '');
    _menuController.open();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _searchFocusNode.requestFocus();
    });
  }

  void _select(String value) {
    _menuController.close();
    widget.onSelected(value);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final normalizedQuery = _query.trim().toLowerCase();
    final localizedAllBranches = context.tr('All Branches').toLowerCase();
    final showFavorites =
        normalizedQuery.isEmpty ||
        'favorite branches'.contains(normalizedQuery) ||
        context.tr('Favorite Branches').toLowerCase().contains(normalizedQuery);
    final showHead =
        normalizedQuery.isEmpty ||
        _headRef.toLowerCase().contains(normalizedQuery);
    final filteredBranches = widget.branches
        .where(
          (branch) =>
              normalizedQuery.isEmpty ||
              branch.toLowerCase().contains(normalizedQuery),
        )
        .toList(growable: false);
    final currentBranches = filteredBranches
        .where((branch) => branch == widget.currentBranch)
        .toList(growable: false);
    final favoriteBranches = filteredBranches
        .where(
          (branch) =>
              branch != widget.currentBranch &&
              widget.favoriteBranches.contains(branch),
        )
        .toList(growable: false);
    final favoriteTreeRows = normalizedQuery.isEmpty
        ? buildWorkspaceBranchTreeRows(favoriteBranches, namespace: 'favorite')
        : <WorkspaceBranchTreeRow>[
            for (final branch in favoriteBranches)
              WorkspaceBranchTreeRow(
                segment: branch,
                fullPath: branch,
                namespace: 'favorite',
                branch: branch,
                depth: 0,
                hasChildren: false,
              ),
          ];
    final otherBranches = filteredBranches
        .where(
          (branch) =>
              branch != widget.currentBranch &&
              !widget.favoriteBranches.contains(branch),
        )
        .toList(growable: false);
    final showAllBranches =
        normalizedQuery.isEmpty ||
        'all branches'.contains(normalizedQuery) ||
        localizedAllBranches.contains(normalizedQuery);

    return MenuAnchor(
      controller: _menuController,
      menuChildren: <Widget>[
        SizedBox(
          width: 320,
          height: 320,
          child: Padding(
            padding: const EdgeInsets.all(AleraTokens.space8),
            child: Column(
              crossAxisAlignment: .stretch,
              children: <Widget>[
                TextField(
                  key: const ValueKey<String>(
                    'git-history-branch-perspective-search',
                  ),
                  controller: _searchController,
                  focusNode: _searchFocusNode,
                  textInputAction: .search,
                  decoration: InputDecoration(
                    isDense: true,
                    hintText: context.tr('Search branches'),
                    prefixIcon: const Icon(Icons.search, size: 16),
                    border: const OutlineInputBorder(),
                  ),
                  onChanged: (value) => setState(() => _query = value),
                ),
                const SizedBox(height: AleraTokens.space8),
                Expanded(
                  child: ListView(
                    primary: false,
                    padding: EdgeInsets.zero,
                    children: <Widget>[
                      if (showFavorites)
                        MenuItemButton(
                          key: const ValueKey('git-history-favorites-only'),
                          style: _compactMenuStyle,
                          onPressed: () => _select(_favoritesPerspective),
                          leadingIcon: Icon(
                            widget.favoritesOnly
                                ? AleraIcons.check
                                : Icons.star_rounded,
                            size: AleraIconButton.defaultIconSize,
                            color: widget.favoritesOnly
                                ? AleraTokens.accent
                                : AleraTokens.warning,
                          ),
                          child: Text(
                            '${context.tr('Favorite Branches')} '
                            '(${widget.branches.where(widget.favoriteBranches.contains).length})',
                          ),
                        ),
                      if (showHead)
                        MenuItemButton(
                          key: const ValueKey<String>(
                            'git-history-head-perspective',
                          ),
                          style: _compactMenuStyle,
                          onPressed: () => _select(_headPerspective),
                          leadingIcon:
                              (!widget.allBranches &&
                                  widget.selectedRef == _headRef)
                              ? const Icon(Icons.check, size: 16)
                              : const SizedBox(width: 16),
                          child: AleraSearchHighlightedText(
                            text: _headRef,
                            query: _query,
                          ),
                        ),
                      if (showAllBranches)
                        MenuItemButton(
                          style: _compactMenuStyle,
                          onPressed: () => _select(_allBranchesPerspective),
                          leadingIcon:
                              widget.allBranches && !widget.favoritesOnly
                              ? const Icon(Icons.check, size: 16)
                              : const SizedBox(width: 16),
                          child: AleraSearchHighlightedText(
                            text: context.tr('All Branches'),
                            query: _query,
                          ),
                        ),
                      if (filteredBranches.isNotEmpty)
                        const Divider(height: AleraTokens.space12),
                      if (currentBranches.isNotEmpty)
                        _sectionHeader(
                          context.tr('Current Branch'),
                          AleraTokens.accent,
                        ),
                      for (final branch in currentBranches)
                        _branchOption(branch),
                      if (favoriteBranches.isNotEmpty)
                        _sectionHeader(
                          '${context.tr('Favorite Branches')} · '
                          '${favoriteBranches.length}',
                          AleraTokens.warning,
                          icon: Icons.star_rounded,
                        ),
                      for (final row in favoriteTreeRows)
                        if (row.branch == null)
                          _favoriteFolderOption(row)
                        else
                          _branchOption(
                            row.branch!,
                            depth: row.depth,
                            label: row.segment,
                          ),
                      if (otherBranches.isNotEmpty)
                        _sectionHeader(
                          context.tr('Other Branches'),
                          AleraTokens.foregroundMuted,
                        ),
                      for (final branch in otherBranches) _branchOption(branch),
                      if (!showHead &&
                          !showFavorites &&
                          !showAllBranches &&
                          filteredBranches.isEmpty)
                        Padding(
                          padding: const EdgeInsets.all(AleraTokens.space12),
                          child: Text(
                            context.tr('No matching branches'),
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: AleraTokens.foregroundMuted,
                            ),
                          ),
                        ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
      builder: (context, controller, child) => Tooltip(
        message: context.tr('Branch Perspective'),
        child: InkWell(
          key: const ValueKey<String>('git-history-branch-perspective-menu'),
          borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
          onTap: controller.isOpen ? controller.close : _open,
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space4,
              vertical: AleraTokens.space2,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 220),
                  child: Text(
                    context.tr(widget.label),
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: theme.textTheme.labelMedium?.copyWith(
                      color: AleraTokens.foregroundMuted,
                    ),
                  ),
                ),
                const SizedBox(width: AleraTokens.space4),
                const Icon(
                  AleraIcons.chevronDown,
                  size: 14,
                  color: AleraTokens.foregroundMuted,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _sectionHeader(String title, Color color, {IconData? icon}) {
    return Padding(
      padding: const EdgeInsets.only(
        left: AleraTokens.space12,
        top: AleraTokens.space4,
        bottom: AleraTokens.space2,
      ),
      child: Row(
        children: <Widget>[
          if (icon != null) ...<Widget>[
            Icon(icon, size: 14, color: color),
            const SizedBox(width: AleraTokens.space4),
          ],
          Text(
            title,
            style: Theme.of(context).textTheme.labelSmall
                ?.copyWith(color: color, fontWeight: .w700),
          ),
        ],
      ),
    );
  }

  Widget _favoriteFolderOption(WorkspaceBranchTreeRow row) {
    return Padding(
      key: ValueKey<String>('git-history-favorite-folder:${row.identity}'),
      padding: EdgeInsets.only(
        left: AleraTokens.space12 + row.depth * AleraTokens.space12,
        top: AleraTokens.space2,
        bottom: AleraTokens.space2,
      ),
      child: Row(
        children: <Widget>[
          const Icon(
            AleraIcons.chevronRight,
            size: 12,
            color: AleraTokens.foregroundFaint,
          ),
          const SizedBox(width: AleraTokens.space4),
          Expanded(
            child: Tooltip(
              message: row.fullPath,
              child: Text(
                row.segment,
                maxLines: 1,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.labelSmall
                    ?.copyWith(color: AleraTokens.foregroundMuted),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _branchOption(String branch, {int depth = 0, String? label}) {
    final isFavorite = widget.favoriteBranches.contains(branch);
    final isCurrent = branch == widget.currentBranch;
    final isSelected =
        !widget.allBranches &&
        (widget.selectedRef == branch ||
            (widget.selectedRef == null && isCurrent));
    return MenuItemButton(
      key: ValueKey('git-history-branch-option:$branch'),
      style: ButtonStyle(
        minimumSize: _compactMenuStyle.minimumSize,
        maximumSize: _compactMenuStyle.maximumSize,
        padding: _compactMenuStyle.padding,
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        backgroundColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.hovered)) {
            return isFavorite
                ? AleraTokens.warning.withValues(alpha: 0.2)
                : AleraTokens.accent.withValues(alpha: 0.12);
          }
          if (isCurrent) return AleraTokens.accent.withValues(alpha: 0.1);
          return isFavorite ? AleraTokens.warning.withValues(alpha: 0.1) : null;
        }),
      ),
      trailingIcon: AleraIconButton(
        key: ValueKey('git-history-branch-favorite:$branch'),
        tooltip: isFavorite ? 'Remove From Favorites' : 'Add To Favorites',
        icon: isFavorite ? Icons.star_rounded : Icons.star_border_rounded,
        iconSize: 18,
        minSize: 28,
        iconColor: isFavorite
            ? AleraTokens.warning
            : AleraTokens.foregroundMuted,
        onPressed: () => widget.onToggleFavorite(branch),
      ),
      onPressed: () => _select(branch),
      leadingIcon: isSelected
          ? const Icon(Icons.check, size: 16, color: AleraTokens.accent)
          : const SizedBox(width: 16),
      child: Tooltip(
        message: branch,
        child: Padding(
          padding: EdgeInsets.only(left: depth * AleraTokens.space12),
          child: Row(
            children: <Widget>[
              Expanded(
                child: AleraSearchHighlightedText(
                  text: label ?? branch,
                  query: _query,
                  maxLines: 1,
                  overflow: .ellipsis,
                ),
              ),
              if (isCurrent) ...<Widget>[
                const SizedBox(width: AleraTokens.space4),
                Text(
                  context.tr('Current'),
                  style: Theme.of(context).textTheme.labelSmall
                      ?.copyWith(color: AleraTokens.accent, fontWeight: .w700),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
