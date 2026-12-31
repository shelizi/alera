part of '../alera_management_ui.dart';

extension _PanelRefresh on _ManagementAgentPanelState {
  /// The Host removed messages, so what was read before is not valid.
  void _forgetTranscript() {
    _sync.lastHistory = null;
    _sync.lastSavedCursor = null;
    _historyCaughtUp = false;
    _draftController.resetTranscriptState();
    _revealed.clear();
    _toolDetails.clear();
    _finder.current = null;
  }

  void _schedule({bool immediate = false}) =>
      _sync.schedule(immediate: immediate);

  Future<void> _refresh() async {
    if (_disposed || !_canRead) return;
    unawaited(_work?.showChat(_sessionId));
    var requestEpoch = _selectionEpoch;
    if (_refreshing || _loadingOlder || _busy) {
      _refreshAgain = true;
      return;
    }
    _refreshing = true;
    _refreshAgain = false;
    _sync.cancelPolling();
    var statusVerified = false;
    var listFailed = false;
    try {
      if (_listDirty || !_recent(_lastList, 2200)) {
        try {
          final list = await _sync.syncSessionList(
            isCurrent: () =>
                mounted && _canRead && requestEpoch == _selectionEpoch,
            busy: () => _busy,
          );
          if (list == null) return;
          final sessions = list.sessions;
          final ids = list.ids;
          if (!list.sameList) setState(() {});
          final pending = _memory.pendingCreate;
          if (_listed && pending != null && ids.contains(pending['id'])) {
            _memory.pendingCreate = null;
            _select(pending['id'] as String, refresh: false);
            if (_single) return;
          } else if (_single) {
            if (!ids.contains(_sessionId)) return;
          } else if (!(widget.page && _inRoom) &&
              (_sessionId == null || !ids.contains(_sessionId))) {
            if (_sessionId != null &&
                widget.onChosen != null &&
                !widget.roomElsewhere &&
                !_inRoom) {
              _openRoom('');
            }
            _select(_firstSession(sessions), refresh: false, chosen: false);
          }
        } catch (_) {
          if (!mounted || !_canRead || requestEpoch != _selectionEpoch || _busy)
            return;
          _listDirty = true;
          if (_sessionId == null) rethrow;
          listFailed = true;
        }
      }
      final id = _sessionId;
      if (id == null) {
        final failed =
            _error?.startsWith('Could not refresh Management Agent') == true;
        if (failed || _syncWarning != null) {
          setState(() {
            _syncWarning = null;
            if (failed) _error = null;
          });
        }
        return;
      }
      requestEpoch = _selectionEpoch;
      final epoch = _selectionEpoch;
      final beforeCache = _memory.cache(id);
      final beforeMessages = beforeCache.messages;
      final beforeCount = beforeMessages.length;
      final beforeLast = beforeMessages.lastOrNull;
      final beforeLastKey = beforeLast?.key;
      final beforeLastKind = beforeLast?.kind;
      final beforeLastText = beforeLast?.text;
      final beforeLastActionId = beforeLast?.actionId;
      final beforeLastAttachmentsLen = beforeLast?.attachments.length ?? 0;
      final beforePrev = beforeCount >= 2
          ? beforeMessages[beforeCount - 2]
          : null;
      final beforePrevKey = beforePrev?.key;
      final beforePrevText = beforePrev?.text;
      final beforeHasOlder = beforeCache.hasOlder;
      final beforeHistoryLoaded = beforeCache.historyLoaded;
      final beforeGap = beforeCache.historyGap;
      final beforePruned = beforeCache.historyPruned;
      final beforeLocalLimit = beforeCache.localLimit;
      final beforeHasOutgoing = _memory.outgoing(id) != null;
      final beforeSyncWarning = _syncWarning;
      var statusChanged = false;
      final synced = await _sync.syncConversation(
        id: id,
        isCurrent: () => _isCurrent(id, epoch),
        busy: () => _busy,
        drawnCaughtUp: _drawnCaughtUp,
        syncDraft: _syncDraft,
        forgetTranscript: () {
          _forgetTranscript();
          _forceFollow = true;
        },
        statusApplied: (changed) {
          if (changed) {
            statusChanged = true;
            setState(() {});
          }
          _trackTurn();
          _suggest();
          _prepareAgent();
        },
        markStatusVerified: () {
          statusVerified = true;
        },
      );
      if (synced == null) return;
      final cache = synced.cache;
      final beforeVersion = synced.beforeVersion;
      final changed = synced.changed;
      final arrived = synced.arrived;
      if (!_isCurrent(id, epoch)) return;
      if (_syncWarning != null || listFailed) {
        setState(
          () => _syncWarning = listFailed
              ? 'Session list sync interrupted. Retrying automatically.'
              : null,
        );
      }
      final news =
          cache.version != beforeVersion ||
          _place.restoring ||
          arrived ||
          _drawnCaughtUp != _historyCaughtUp;
      if (news) {
        _noticeAnswers(cache.messages);
        // Whether the reader is at the end is known from their own scrolling,
        // never from a position captured when polling started.
        if (_forceFollow) _place.setFollowing(true);
        final follow = _place.following;
        final afterMessages = cache.messages;
        final tailOnly =
            !statusChanged &&
            !_place.restoring &&
            !arrived &&
            _drawnCaughtUp == _historyCaughtUp &&
            beforeSyncWarning == null &&
            !listFailed &&
            !_finder.isOpen &&
            _rows.isNotEmpty &&
            _rows.last.kind == ManagementRowKind.message &&
            _rows.last.start == afterMessages.length - 1 &&
            _rows.last.end == afterMessages.length &&
            beforeCount > 0 &&
            afterMessages.length == beforeCount &&
            beforeLastKey != null &&
            beforeLastKind == 'assistant' &&
            afterMessages.last.key == beforeLastKey &&
            afterMessages.last.kind == 'assistant' &&
            afterMessages.last.text != beforeLastText &&
            afterMessages.last.actionId == beforeLastActionId &&
            afterMessages.last.attachments.length == beforeLastAttachmentsLen &&
            beforeHasOlder == cache.hasOlder &&
            beforeHistoryLoaded == cache.historyLoaded &&
            beforeGap == cache.historyGap &&
            beforePruned == cache.historyPruned &&
            beforeLocalLimit == cache.localLimit &&
            beforeHasOutgoing == (_memory.outgoing(id) != null) &&
            (beforeCount < 2 ||
                (afterMessages[beforeCount - 2].key == beforePrevKey &&
                    afterMessages[beforeCount - 2].text == beforePrevText));
        if (tailOnly) {
          _tailSessionId = id;
          _tailMessage = afterMessages.last;
          _tailVersion.value++;
        } else {
          _tailMessage = null;
          _tailSessionId = null;
          setState(() {});
        }
        if (_place.restoring) {
          _restoreScroll();
        } else if (follow) {
          _scrollToLatest(id, epoch);
        }
      }
      if (!_place.restoring) _settleHeld();
      // Without a frame nothing else notices that the place was reached.
      if (!changed && !news) _seePlace();
      _forceFollow = false;
      if (_lostHost) {
        _lostHost = false;
        _diagrams.retry();
      }
      _sendNextQueued(id);
    } catch (_) {
      _lostHost = true;
      if (mounted && _canRead && !_busy && requestEpoch == _selectionEpoch) {
        _historyCaughtUp = false;
        setState(() {
          if (statusVerified) {
            _syncWarning = 'History sync interrupted. Cached messages retained; retrying automatically.';
          } else {
            _fresh = false;
            _syncWarning = null;
            _listDirty = true;
            _error = 'Could not refresh Management Agent. Cached history is read-only until reconnected.';
          }
        });
      }
    } finally {
      _refreshing = false;
      if (!_disposed && !_busy && !_loadingOlder)
        _schedule(immediate: _refreshAgain);
    }
  }

  Future<void> _run(Future<void> Function() action) async {
    if (_busy || !_canControl) return;
    _sync.cancelPolling();
    setState(() {
      _busy = true;
      _showReceiptArchive = false;
      _chosen.invalidate(); // Reads that started before this change.
      _error = null;
    });
    try {
      await action();
    } catch (_) {
      if (mounted)
        setState(() {
          _fresh = false;
          _error = 'Request failed or its outcome is unknown. Inspect current state before retrying.';
        });
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _fresh = false;
          _settling = _error == null;
        });
        _listDirty = true;
        final requested = _queuedNavigationId;
        _queuedNavigationId = null;
        if (requested != null && _canRead) {
          _settings = false;
          _select(requested, refresh: false);
        }
        await _refresh();
        if (mounted) setState(() => _settling = false);
      }
    }
  }

  Future<void> _loadOlder() async {
    final id = _sessionId;
    if (id == null) return;
    final epoch = _selectionEpoch;
    await _sync.loadOlder(
      id: id,
      isCurrent: () => _isCurrent(id, epoch),
      busy: () => _busy,
      notify: () {
        if (mounted) setState(() {});
      },
      admitEarlierAnswers: (messages) {
        // Earlier answers were written long ago; they are not news.
        _draftController.knownAnswers?.addAll([
          for (final message in messages)
            if (message.kind == 'assistant' &&
                !_revealed.containsKey(message.key))
              ?message.key,
        ]);
      },
    );
  }
}
