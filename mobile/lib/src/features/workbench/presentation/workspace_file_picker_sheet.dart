import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_change_observer.dart';
import 'package:flutter/material.dart';
import 'package:logging/logging.dart';
import 'package:path/path.dart' as p;

final Logger _logger = Logger('WorkspaceFilePickerSheet');

/// Quick Open over a workspace, as a searchable sheet that pops the chosen
/// relative path. Shared by the Codex chat composer and the terminal.
///
/// The session lifecycle arrives as callbacks rather than a client, so the
/// caller decides whether it goes through a Codex controller or straight to the
/// runtime client.
class const WorkspaceFilePickerSheet({
  super.key,
  required final Future<MobileWorkspaceQuickOpenSession> Function() start,
  required final Future<List<MobileWorkspaceQuickOpenMatch>> Function(
    MobileWorkspaceQuickOpenSession session,
    String query,
  )
  search,
  required final Future<void> Function(MobileWorkspaceQuickOpenSession session)
  stop,
  final MobileCodexWorkspaceClient? watchClient,
  final String? workspaceId,
}) extends StatefulWidget {
  @override
  State<WorkspaceFilePickerSheet> createState() =>
      _WorkspaceFilePickerSheetState();
}

class _WorkspaceFilePickerSheetState extends State<WorkspaceFilePickerSheet> {
  final TextEditingController _query = TextEditingController();
  MobileWorkspaceQuickOpenSession? _session;
  List<MobileWorkspaceQuickOpenMatch> _matches =
      const <MobileWorkspaceQuickOpenMatch>[];
  Timer? _debounce;
  Object? _error;
  var _loading = true;
  var _generation = 0;
  var _scopeGeneration = 0;
  String _queryText = '';
  bool _starting = false;
  bool _indexDirty = false;
  bool _stale = false;
  bool _refreshScheduled = false;
  late final _changeObserver = MobileWorkspaceChangeObserver(
    filenamesOnly: true,
    onChanged: () {
      if (!mounted) return;
      setState(() {
        _indexDirty = true;
        _stale = true;
      });
      _scheduleRefresh();
    },
  );

  void _scheduleRefresh() {
    if (!mounted ||
        _refreshScheduled ||
        !_indexDirty ||
        _loading ||
        _starting) {
      return;
    }
    if (ModalRoute.of(context)?.isCurrent == false) return;
    _refreshScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _refreshScheduled = false;
      if (mounted &&
          _indexDirty &&
          !_loading &&
          !_starting &&
          ModalRoute.of(context)?.isCurrent != false) {
        unawaited(_start(retain: true));
      }
    });
  }

  @override
  void initState() {
    super.initState();
    _query.addListener(_scheduleSearch);
    unawaited(_start());
  }

  @override
  void didUpdateWidget(covariant WorkspaceFilePickerSheet oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.workspaceId != widget.workspaceId ||
        !identical(oldWidget.watchClient, widget.watchClient)) {
      _scopeGeneration++;
      _generation++;
      _debounce?.cancel();
      final old = _session;
      _session = null;
      if (old != null) unawaited(_stop(old, stop: oldWidget.stop));
      _starting = false;
      unawaited(_start());
    }
  }

  @override
  void dispose() {
    _scopeGeneration++;
    _generation++;
    _changeObserver.dispose();
    _query.removeListener(_scheduleSearch);
    _query.dispose();
    _debounce?.cancel();
    final session = _session;
    if (session != null) {
      unawaited(_stop(session));
    }
    super.dispose();
  }

  Future<void> _stop(
    MobileWorkspaceQuickOpenSession session, {
    Future<void> Function(MobileWorkspaceQuickOpenSession)? stop,
  }) async {
    try {
      await (stop ?? widget.stop)(session);
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not stop a mobile Quick Open session.',
        error,
        stackTrace,
      );
    }
  }

  Future<void> _start({bool retain = false}) async {
    if (_starting) return;
    final scope = _scopeGeneration;
    final start = widget.start;
    final stop = widget.stop;
    bool current() => mounted && scope == _scopeGeneration;
    final refreshIndex = retain && _indexDirty;
    _starting = true;
    _indexDirty = false;
    _debounce?.cancel();
    _generation++;
    final old = _session;
    _session = null;
    if (mounted) {
      setState(() {
        _loading = true;
        _stale = retain;
        _error = null;
        if (!retain) _matches = const [];
      });
    }
    try {
      final client = widget.watchClient;
      final workspace = widget.workspaceId;
      final MobileWorkspaceQuickOpenSession session;
      if (refreshIndex &&
          old != null &&
          client is MobileRuntimeClient &&
          workspace != null) {
        // Keep the previous Host snapshot alive only while the delta is built.
        try {
          session = await client.startWorkspaceQuickOpen(
            workspace,
            previousSessionId: old.id,
          );
        } finally {
          unawaited(_stop(old, stop: stop));
        }
      } else {
        if (old != null) await _stop(old, stop: stop);
        if (!current()) return;
        session = await start();
      }
      if (!current()) {
        await _stop(session, stop: stop);
        return;
      }
      _session = session;
      await _search();
    } on Object catch (error, stackTrace) {
      _logger.warning('Quick Open indexing failed.', error, stackTrace);
      if (current()) {
        setState(() {
          _error = error;
          _loading = false;
        });
      }
    } finally {
      if (current()) {
        _starting = false;
        _scheduleRefresh();
      }
    }
  }

  void _scheduleSearch() {
    final query = _query.text;
    if (_queryText == query) return; // Caret changes do not search again.
    _queryText = query;
    _debounce?.cancel();
    // Invalidate immediately, not after the debounce. A previous response
    // or visible result must not select a file for a different query.
    _generation++;
    setState(() {
      _matches = const [];
      if (_session != null) {
        _loading = true;
        _error = null;
      }
    });
    if (_session != null) {
      _debounce = Timer(const Duration(milliseconds: 180), () {
        if (_indexDirty && !_starting) {
          unawaited(_start(retain: true));
        } else {
          unawaited(_search());
        }
      });
    }
  }

  Future<void> _search() async {
    final session = _session;
    if (session == null) return;
    final generation = ++_generation;
    if (mounted) {
      setState(() {
        _error = null;
        _loading = true;
      });
    }
    try {
      final matches = await widget.search(session, _queryText);
      if (!mounted || generation != _generation) return;
      setState(() {
        _matches = matches;
        _loading = false;
        _stale = _indexDirty;
      });
    } on Object catch (error, stackTrace) {
      _logger.warning('Quick Open search failed.', error, stackTrace);
      if (mounted && generation == _generation) {
        if (identical(_session, session)) {
          _session = null;
          unawaited(_stop(session));
        }
        setState(() {
          _error = error;
          _loading = false;
          _stale = true;
        });
      }
    } finally {
      _scheduleRefresh();
    }
  }

  void _retry() {
    if (_session == null || _indexDirty || _stale) {
      unawaited(_start(retain: true));
      return;
    }
    unawaited(_search());
  }

  @override
  Widget build(BuildContext context) {
    final client = widget.watchClient;
    _changeObserver.bind(
      client is MobileRuntimeClient ? client : null,
      widget.workspaceId ?? '',
      active: ModalRoute.of(context)?.isCurrent ?? true,
    );
    _scheduleRefresh();
    return SafeArea(
      child: Column(
        children: <Widget>[
          Padding(
            padding: AleraTokens.contentPadding,
            child: TextField(
              controller: _query,
              autofocus: true,
              textInputAction: TextInputAction.search,
              decoration: InputDecoration(
                labelText: mobileText(context, 'Workspace File'),
                prefixIcon: const Icon(Icons.search),
                suffixIcon: _queryText.isEmpty
                    ? null
                    : IconButton(
                        tooltip: mobileText(context, 'Clear file search'),
                        onPressed: _query.clear,
                        icon: const Icon(Icons.close),
                      ),
              ),
              onSubmitted: (_) {
                if (_session == null) return;
                _debounce?.cancel();
                if (_indexDirty && !_starting) {
                  unawaited(_start(retain: true));
                } else {
                  unawaited(_search());
                }
              },
            ),
          ),
          if (_loading)
            const LinearProgressIndicator(minHeight: AleraTokens.space2),
          if (_error != null && _matches.isNotEmpty)
            Row(
              children: [
                const Expanded(
                  child: MobileText('File list may be out of date.'),
                ),
                TextButton(onPressed: _retry, child: const MobileText('Retry')),
              ],
            ),
          Expanded(
            child: _error != null && _matches.isEmpty
                ? Center(
                    child: Padding(
                      padding: AleraTokens.contentPadding,
                      child: Column(
                        mainAxisSize: .min,
                        children: <Widget>[
                          const MobileText(
                            'Workspace files could not be loaded.',
                            textAlign: .center,
                          ),
                          const SizedBox(height: AleraTokens.space12),
                          FilledButton(
                            onPressed: _retry,
                            child: const MobileText('Retry'),
                          ),
                        ],
                      ),
                    ),
                  )
                : _loading && _matches.isEmpty
                ? const Center(child: MobileText('Finding files…'))
                : _matches.isEmpty
                ? const Center(child: MobileText('No matching files'))
                : ListView.builder(
                    keyboardDismissBehavior:
                        ScrollViewKeyboardDismissBehavior.onDrag,
                    itemCount: _matches.length,
                    itemBuilder: (context, index) {
                      final match = _matches[index];
                      return ListTile(
                        key: ValueKey(match.relativePath),
                        enabled: !_loading && !_stale,
                        minTileHeight: AleraTokens.minTapTarget,
                        leading: Icon(workspaceFileIcon(match.relativePath)),
                        title: Text(
                          match.relativePath,
                          maxLines: 3,
                          overflow: TextOverflow.ellipsis,
                        ),
                        onTap: _loading || _stale
                            ? null
                            : () {
                                if (!_loading &&
                                    !_stale &&
                                    _matches.contains(match) &&
                                    _query.text == _queryText) {
                                  Navigator.of(context).pop(match.relativePath);
                                }
                              },
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}

/// Shows [WorkspaceFilePickerSheet] and resolves with the chosen relative path.
Future<String?> showWorkspaceFilePickerSheet(
  BuildContext context, {
  required Future<MobileWorkspaceQuickOpenSession> Function() start,
  required Future<List<MobileWorkspaceQuickOpenMatch>> Function(
    MobileWorkspaceQuickOpenSession session,
    String query,
  )
  search,
  required Future<void> Function(MobileWorkspaceQuickOpenSession session) stop,
  MobileCodexWorkspaceClient? watchClient,
  String? workspaceId,
}) {
  return showModalBottomSheet<String>(
    context: context,
    isScrollControlled: true,
    showDragHandle: true,
    useSafeArea: true,
    builder: (context) => Padding(
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: FractionallySizedBox(
        heightFactor: 0.88,
        child: WorkspaceFilePickerSheet(
          start: start,
          search: search,
          stop: stop,
          watchClient: watchClient,
          workspaceId: workspaceId,
        ),
      ),
    ),
  );
}

String workspaceFileBaseName(String path) {
  final normalized = path.replaceAll('\\', '/');
  return normalized.substring(normalized.lastIndexOf('/') + 1);
}

IconData workspaceFileIcon(String path) =>
    switch (p.extension(path).toLowerCase()) {
      '.dart' => Icons.flutter_dash,
      '.rs' => Icons.settings_outlined,
      '.md' || '.mdx' => Icons.description_outlined,
      '.json' || '.yaml' || '.yml' || '.toml' => Icons.data_object,
      '.png' || '.jpg' || '.jpeg' || '.gif' || '.webp' => Icons.image_outlined,
      '.mp4' || '.webm' => Icons.movie_outlined,
      '.mp3' || '.m4a' || '.wav' || '.ogg' || '.flac' => Icons.audiotrack,
      '.sql' => Icons.storage_outlined,
      '.sh' || '.ps1' || '.bat' => Icons.terminal,
      _ => Icons.insert_drive_file_outlined,
    };
