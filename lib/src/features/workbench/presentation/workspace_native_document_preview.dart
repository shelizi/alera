import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';

import 'workspace_document_search.dart';

const _previewChannel = MethodChannel(
  'dev.leynier.alera/native_document_preview',
);

/// Office containers must not pass through a text-size or encoding probe.
bool workspaceNativeOfficeDocumentPath(String path) {
  final extension = path.split('.').last.toLowerCase();
  return const {
        'doc',
        'docx',
        'docm',
        'xls',
        'xlsx',
        'xlsm',
        'ppt',
        'pptx',
        'pptm',
      }.contains(extension) &&
      path.contains('.');
}

/// Non-text document formats that can fall back to the native document preview
/// inside a Git diff tab when a text diff is unavailable.
bool workspaceGitDiffNativePreviewDocumentPath(String path) {
  if (workspaceNativeOfficeDocumentPath(path)) return true;
  if (!path.contains('.')) return false;
  final extension = path.split('.').last.toLowerCase();
  return const {'odt', 'ods', 'odp', 'rtf'}.contains(extension);
}

/// Page-like documents use a reading-width viewport; spreadsheets need
/// more horizontal space. A narrower pane always uses its available width.
double? workspaceNativeDocumentCenteredWidth(String path) {
  final extension = path.split('.').last.toLowerCase();
  if (!path.contains('.')) return null;
  if (const {'xls', 'xlsx', 'xlsm'}.contains(extension)) return 1280;
  if (const {
    'doc',
    'docx',
    'docm',
    'ppt',
    'pptx',
    'pptm',
  }.contains(extension)) {
    return 960;
  }
  return null;
}

String _failureMessage(int? code) => switch (code) {
  -2 => 'Native document preview is not supported on this platform.',
  -3 => 'The document is missing, unreadable, or outside the workspace.',
  -4 => 'Native preview is blocked for an untrusted, protected, or non-local document.',
  -5 => 'No compatible native preview handler is installed.',
  -6 => 'The document preview window is unavailable.',
  -7 => 'The installed preview handler could not open this document.',
  -8 => 'The document preview timed out. The document may be complex or Office may be busy.',
  -9 => 'The document preview process stopped unexpectedly.',
  _ => 'Native document preview is unavailable.',
};

/// Office containers and unsupported text formats may use a native handler.
/// The original platform-open action remains the fallback. Word/Excel
/// never become editable CodeForge documents.
class WorkspaceNativeDocumentPreview extends StatefulWidget {
  const WorkspaceNativeDocumentPreview({
    super.key,
    required this.root,
    required this.relativePath,
    required this.fallback,
    required this.onOpenWithDefaultApplication,
    this.channel = _previewChannel,
    this.platformEnabled,
  });

  final String root;
  final String relativePath;
  final Widget fallback;
  final VoidCallback onOpenWithDefaultApplication;

  @visibleForTesting
  final MethodChannel channel;

  @visibleForTesting
  final bool? platformEnabled;

  @override
  State<WorkspaceNativeDocumentPreview> createState() =>
      _WorkspaceNativeDocumentPreviewState();
}

class _WorkspaceNativeDocumentPreviewState
    extends State<WorkspaceNativeDocumentPreview>
    with WidgetsBindingObserver {
  final _viewport = GlobalKey();
  final _documentSearch = GlobalKey<WorkspaceDocumentSearchState>();
  Timer? _timer;
  ui.FlutterView? _view;
  ModalRoute<dynamic>? _route;
  bool _tickerEnabled = true;
  bool _failed = false;
  String? _failure;
  bool _busy = false;
  bool _ready = false;
  // A resize or temporary pause is not a new document load. Keep the
  // startup controls out of the layout after the first ready response.
  bool _hasBeenReady = false;
  bool _fullWidth = false;
  int? _id;
  int _generation = 0;

  bool get _enabled =>
      widget.platformEnabled ?? (!kIsWeb && Platform.isWindows);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _configure();
  }

  void _configure() {
    _timer?.cancel();
    if (_enabled && !_failed) {
      // Periodic lease checks keep the native anchor hidden if the Dart
      // view disappears or stops responding. No Flutter frame loop required.
      _timer = Timer.periodic(
        const Duration(milliseconds: 100),
        (_) => unawaited(_sync()),
      );
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _view = View.of(context);
    _route = ModalRoute.of(context);
    _tickerEnabled = TickerMode.valuesOf(context).enabled;
    _afterFrame();
  }

  @override
  void didUpdateWidget(covariant WorkspaceNativeDocumentPreview oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.root != widget.root ||
        oldWidget.relativePath != widget.relativePath ||
        oldWidget.channel != widget.channel ||
        oldWidget.platformEnabled != widget.platformEnabled) {
      _generation++;
      final oldId = _id;
      _id = null;
      _failed = false;
      _failure = null;
      _ready = false;
      _hasBeenReady = false;
      _fullWidth = false;
      if (oldId != null) unawaited(_close(oldWidget.channel, oldId));
      _configure();
    }
    _afterFrame();
  }

  void _afterFrame() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_sync());
    });
  }

  @override
  void didChangeMetrics() => _afterFrame();

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // A native preview child can own focus without Flutter being active.
    // Hidden/minimized views are still paused by geometry/lifecycle checks.
    unawaited(_sync());
  }

  static Future<void> _close(MethodChannel channel, int id) async {
    try {
      await channel.invokeMethod<void>('close', <String, Object>{'id': id});
    } catch (_) {
      // The runner's lease expires independently if the channel is gone.
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    _generation++;
    final id = _id;
    _id = null;
    if (id != null) unawaited(_close(widget.channel, id));
    super.dispose();
  }

  /// HWNDs sit above Flutter's raster layers. Hide if a dialog/route,
  /// offstage pane, clipping, drag barrier, or sampled overlay covers this
  /// viewport. Reject partial bounds instead of painting over other controls.
  Map<String, Object>? _geometry() {
    final view = _view;
    final render = _viewport.currentContext?.findRenderObject();
    final lifecycle = WidgetsBinding.instance.lifecycleState;
    if (view == null ||
        render is! RenderBox ||
        !render.attached ||
        !render.hasSize ||
        render.size.isEmpty ||
        !_tickerEnabled ||
        _route?.isCurrent == false ||
        lifecycle == AppLifecycleState.hidden ||
        lifecycle == AppLifecycleState.paused ||
        lifecycle == AppLifecycleState.detached) {
      return null;
    }
    final origin = render.localToGlobal(Offset.zero);
    final end = render.localToGlobal(render.size.bottomRight(Offset.zero));
    final dpr = view.devicePixelRatio;
    if (!origin.isFinite || !end.isFinite || dpr <= 0) return null;
    final left = (origin.dx * dpr).ceil();
    final top = (origin.dy * dpr).ceil();
    final right = (end.dx * dpr).floor();
    final bottom = (end.dy * dpr).floor();
    if (left < 0 ||
        top < 0 ||
        right <= left ||
        bottom <= top ||
        right > view.physicalSize.width ||
        bottom > view.physicalSize.height) {
      return null;
    }
    // Also detect non-route overlays with a blocking hit-test barrier.
    for (final fx in <double>[0.08, 0.5, 0.92]) {
      for (final fy in <double>[0.08, 0.5, 0.92]) {
        final point = Offset(
          origin.dx + (end.dx - origin.dx) * fx,
          origin.dy + (end.dy - origin.dy) * fy,
        );
        final hit = HitTestResult();
        RendererBinding.instance.hitTestInView(hit, point, view.viewId);
        if (!hit.path.any((entry) => identical(entry.target, render))) {
          return null;
        }
      }
    }
    return <String, Object>{
      'viewId': view.viewId,
      'left': left,
      'top': top,
      'right': right,
      'bottom': bottom,
    };
  }

  Future<void> _sync() async {
    if (!mounted || !_enabled || _failed || _busy) return;
    _busy = true;
    final generation = _generation;
    final channel = widget.channel;
    try {
      final rect = _geometry();
      var id = _id;
      if (id == null) {
        if (rect == null) return;
        id = await channel.invokeMethod<int>('open', <String, Object>{
          ...rect,
          'root': widget.root,
          'path': widget.relativePath,
        });
        if (!mounted || generation != _generation) {
          if (id != null && id > 0) await _close(channel, id);
          return;
        }
        if (id == null || id <= 0) {
          _fallback(_failureMessage(null));
          return;
        }
        _id = id;
      }
      // Recalculate after the awaited open; a dialog or resize may have
      // happened before the native worker was allocated.
      final current = _geometry();
      final status = await channel.invokeMethod<int>('update', <String, Object>{
        ...?current,
        'id': id,
        'visible': current != null,
      });
      if (!mounted || generation != _generation) return;
      if (status == null || status < 0 || status > 2) {
        _fallback(_failureMessage(status));
      } else {
        final ready = status == 1;
        if (ready != _ready) {
          setState(() {
            _ready = ready;
            _hasBeenReady = _hasBeenReady || ready;
          });
        }
      }
    } catch (_) {
      if (mounted && generation == _generation) {
        _fallback(_failureMessage(null));
      }
    } finally {
      _busy = false;
    }
  }

  void _fallback(String reason) {
    // Invalidate a pending open too, so a late token is closed instead of
    // reviving a preview the user canceled.
    _generation++;
    _timer?.cancel();
    final id = _id;
    _id = null;
    if (id != null) unawaited(_close(widget.channel, id));
    setState(() {
      _failed = true;
      _failure = reason;
      _ready = false;
      _hasBeenReady = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    if (!_enabled) return widget.fallback;
    if (_failed) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
            child: Text(
              context.tr(_failure ?? _failureMessage(null)),
              textAlign: TextAlign.center,
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          Center(
            child: TextButton(
              onPressed: () {
                setState(() {
                  _failed = false;
                  _failure = null;
                });
                _configure();
                _afterFrame();
              },
              child: Text(context.tr('Retry preview')),
            ),
          ),
          Expanded(child: widget.fallback),
        ],
      );
    }
    _afterFrame();
    final searchSupported = supportsNativeDocumentSearch(widget.relativePath);
    final centeredWidth = workspaceNativeDocumentCenteredWidth(
      widget.relativePath,
    );
    final content = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  context.tr('Read-only preview'),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              if (!_hasBeenReady)
                TextButton(
                  onPressed: () => _fallback('Document preview canceled.'),
                  child: Text(context.tr('Cancel')),
                ),
              if (centeredWidth != null)
                IconButton(
                  tooltip: context.tr(
                    _fullWidth ? 'Center preview' : 'Fit preview to width',
                  ),
                  icon: Icon(
                    _fullWidth
                        ? Icons.align_horizontal_center
                        : Icons.fit_screen,
                    size: 18,
                  ),
                  onPressed: () => setState(() => _fullWidth = !_fullWidth),
                ),
              TextButton.icon(
                onPressed: widget.onOpenWithDefaultApplication,
                icon: const Icon(AleraIcons.external, size: 16),
                label: Text(context.tr('Open with Default Application')),
              ),
            ],
          ),
        ),
        if (searchSupported)
          WorkspaceDocumentSearch(
            key: _documentSearch,
            root: widget.root,
            path: widget.relativePath,
            channel: widget.channel,
            previewId: _id,
            previewReady: _ready,
          ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: ColoredBox(
            color: AleraTokens.bg,
            child: Align(
              alignment: Alignment.topCenter,
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  maxWidth: _fullWidth
                      ? double.infinity
                      : centeredWidth ?? double.infinity,
                ),
                child: SizedBox.expand(
                  child: Listener(
                    key: _viewport,
                    behavior: HitTestBehavior.opaque,
                    child: Center(
                      child: _hasBeenReady
                          ? const SizedBox.shrink()
                          : Column(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                const CircularProgressIndicator(),
                                const SizedBox(height: 12),
                                Text(
                                  context.tr(
                                    'Loading native document preview…',
                                  ),
                                ),
                                Text(
                                  context.tr(
                                    'Large or complex documents may take longer.',
                                  ),
                                ),
                              ],
                            ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
    if (!searchSupported) return content;
    return CallbackShortcuts(
      bindings: <ShortcutActivator, VoidCallback>{
        const SingleActivator(LogicalKeyboardKey.keyF, control: true): () =>
            _documentSearch.currentState?.open(),
      },
      child: Focus(autofocus: true, child: content),
    );
  }
}
