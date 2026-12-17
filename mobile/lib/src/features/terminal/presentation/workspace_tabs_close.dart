part of 'workspace_tabs_screen.dart';

// ignore_for_file: invalid_use_of_protected_member

extension _WorkspaceTabsClose on _WorkspaceTabsScreenState {
  Future<void> _closeReviewedTabs(MobileTabClosePlan plan) async {
    if (!mounted ||
        _closingTabs ||
        plan.targets.isEmpty ||
        _savingEditors.isNotEmpty) {
      return;
    }
    final scope = _scope;
    final epoch = _scopeEpoch;
    final observedWorkspace = ref.read(workspaceClientProvider(scope.$1)).value;
    final observedTerminal = ref.read(terminalClientProvider(scope.$1)).value;
    if (observedWorkspace is! MobileObservedTabRemoval ||
        observedTerminal == null) {
      return;
    }
    final remover = observedWorkspace as MobileObservedTabRemoval;
    final title = plan.scope == MobileTabCloseScope.others
        ? 'Close other tabs?'
        : 'Close tabs to the right?';
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: MobileText(title),
        scrollable: true,
        content: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              mobileText(
                dialogContext,
                'Keep {name}. Close the following {count} shared Host tabs. Running terminal and Agent processes will stop.',
                {
                  'name': plan.anchor.displayTitle,
                  'count': plan.targets.length,
                },
              ),
            ),
            const SizedBox(height: 8),
            Text(
              mobileText(
                dialogContext,
                '{count} excluded · pins, unsent work, transferred or unsupported tabs are kept. Editors are kept because desktop unsaved edits cannot be verified.',
                {'count': plan.skipped},
              ),
            ),
            const Divider(),
            for (final tab in plan.targets)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 4),
                child: Text(
                  tab.displayTitle,
                  style: Theme.of(dialogContext).textTheme.bodyMedium,
                ),
              ),
            const SizedBox(height: 8),
            const MobileText(
              'Closes are sequential. If the list changes or a reply is not confirmed, remaining closes stop.',
            ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(dialogContext, false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(dialogContext, true),
            child: MobileText(
              'Close {count} tabs',
              values: {'count': plan.targets.length},
            ),
          ),
        ],
      ),
    );
    if (confirmed != true ||
        !mounted ||
        !_sameScope(scope, epoch) ||
        _closingTabs ||
        ModalRoute.of(context)?.isCurrent != true) {
      return;
    }

    bool currentConnection() =>
        _sameScope(scope, epoch) &&
        ref.read(workspaceClientProvider(scope.$1)) is AsyncData &&
        identical(
          ref.read(workspaceClientProvider(scope.$1)).value,
          observedWorkspace,
        ) &&
        ref.read(terminalClientProvider(scope.$1)) is AsyncData &&
        identical(
          ref.read(terminalClientProvider(scope.$1)).value,
          observedTerminal,
        );
    bool checkRemaining(
      List<WorkspaceTabSummary> fresh,
      List<WorkspaceTabSummary> remaining,
    ) {
      final ordered = _orderedTabs(fresh);
      final seen = <String>{};
      if (ordered.any(
        (tab) => tab.workspaceId != scope.$2 || !seen.add(tab.id),
      )) {
        return false;
      }
      final index = ordered.indexWhere(
        (tab) => _sameTabIdentity(plan.anchor, tab),
      );
      if (index < 0) return false;
      final protected = _protectedTabIds();
      for (final target in remaining) {
        final targetIndex = ordered.indexWhere((tab) => tab.id == target.id);
        if (targetIndex < 0 ||
            (plan.scope == MobileTabCloseScope.right && targetIndex <= index)) {
          return false;
        }
        final actual = ordered[targetIndex];
        if (!canBatchCloseMobileTab(actual, protected) ||
            !matchesMobileTabCloseObservation(target, actual)) {
          return false;
        }
      }
      return true;
    }

    FocusManager.instance.primaryFocus?.unfocus();
    _cancelPendingSwipeAttach();
    setState(() => _closingTabs = true);
    var closed = 0;
    var stopped = false;
    var uncertain = false;
    // Leave the active view until last, avoiding intermediate PTY attachments.
    final current = ref.read(tabsControllerProvider(scope.$1, scope.$2)).value;
    final active = current == null ? null : _selectedTab(current)?.id;
    final remaining = [
      ...plan.targets.where((tab) => tab.id != active),
      ...plan.targets.where((tab) => tab.id == active),
    ];
    try {
      if (!currentConnection()) {
        stopped = true;
        return;
      }
      var fresh = await observedTerminal.listTabs(scope.$2);
      while (remaining.isNotEmpty) {
        if (!currentConnection() || !checkRemaining(fresh, remaining)) {
          stopped = true;
          break;
        }
        final target = remaining.first;
        // The existing serialized tab.remove effect also terminates the
        // matching PTY. Do not issue a separate terminate or invent a lease.
        // Its ownership check is not a revision/pin CAS; the fresh-list check
        // above is a client-side guard only.
        uncertain = true;
        await remover.removeObservedTab(target);
        if (!currentConnection()) {
          stopped = true;
          break;
        }
        fresh = await observedTerminal.listTabs(scope.$2);
        if (!currentConnection() || fresh.any((tab) => tab.id == target.id)) {
          stopped = true;
          break;
        }
        uncertain = false;
        closed++;
        remaining.removeAt(0);
        _drafts.remove(target.id);
        _visits.forgetTab(scope, target.id);
        if (_rememberedSelection?.tabId == target.id) {
          _rememberedSelection = null;
        }
        _replayCache.invalidateTabs([_cacheKey(target.id)]);
        if (active == target.id && _canOpenTab(plan.anchor)) {
          _selectedTabId = plan.anchor.id;
        }
      }
    } on Object catch (error, stack) {
      stopped = true;
      _WorkspaceTabsScreenState._logger.warning(
        'Reviewed tab close stopped: ${error.runtimeType}',
        null,
        stack,
      );
    } finally {
      if (mounted && _sameScope(scope, epoch)) {
        ref.invalidate(tabsControllerProvider(scope.$1, scope.$2));
        setState(() => _closingTabs = false);
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              stopped
                  ? mobileText(
                      context,
                      'Closed {count} of {total}. {reason} Review before retrying.',
                      {
                        'count': closed,
                        'total': plan.targets.length,
                        'reason': mobileText(
                          context,
                          uncertain
                              ? 'Last close unconfirmed.'
                              : 'Tab list changed or connection unavailable.',
                        ),
                      },
                    )
                  : mobileText(context, 'Closed {count} tabs · {kept} kept', {
                      'count': closed,
                      'kept': plan.skipped,
                    }),
            ),
          ),
        );
      }
    }
  }

  Future<void> _closeTab(WorkspaceTabSummary tab) async {
    if (!mounted || _closingTabs || _savingEditors.isNotEmpty) return;
    final scope = _scope;
    final epoch = _scopeEpoch;
    final hasUnsavedEditorDraft =
        tab.kind == 'editor' &&
        _editorDrafts.keys.any(
          (key) =>
              key.host == scope.$1 &&
              key.workspace == scope.$2 &&
              key.tab == tab.id,
        );
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Close Tab'),
        content: hasUnsavedEditorDraft
            ? Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Text(tab.displayTitle),
                  const SizedBox(height: AleraTokens.spaceSm),
                  const MobileText('Unsaved changes will be lost.'),
                ],
              )
            : Text(tab.displayTitle),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const MobileText('Close'),
          ),
        ],
      ),
    );
    if (confirmed != true ||
        !_sameScope(scope, epoch) ||
        _closingTabs ||
        _savingEditors.isNotEmpty) {
      return;
    }
    final tabsController = ref.read(
      tabsControllerProvider(widget.hostId, widget.workspace.id).notifier,
    );
    try {
      final closed = await tabsController.closeTab(tab);
      if (!closed || !_sameScope(scope, epoch)) return;
      _drafts.remove(tab.id);
      final removedEditorDraft = _editorDrafts.keys.any(
        (key) =>
            key.host == scope.$1 &&
            key.workspace == scope.$2 &&
            key.tab == tab.id,
      );
      if (removedEditorDraft) {
        _editorDrafts.removeWhere(
          (key, _) =>
              key.host == scope.$1 &&
              key.workspace == scope.$2 &&
              key.tab == tab.id,
        );
      }
      _visits.forgetTab(scope, tab.id);
      if (_rememberedSelection?.tabId == tab.id) _rememberedSelection = null;
      _replayCache.invalidateTabs([_cacheKey(tab.id)]);
      if (mounted && (_selectedTabId == tab.id || removedEditorDraft)) {
        setState(() {
          if (_selectedTabId == tab.id) {
            _selectedTabId = null;
          }
        });
      }
    } on Object catch (error, stackTrace) {
      _WorkspaceTabsScreenState._logger.warning(
        'Could not close workspace tab.',
        error,
        stackTrace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not close tab: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    }
  }
}
