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

const _previewChannel = MethodChannel(
  'dev.leynier.alera/native_document_preview',
);

/// Used only after an existing editor reported an unsupported file. The
/// original platform-open widget remains the fallback, including on Linux
/// and macOS. Word/Excel never become editable CodeForge documents.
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
  Timer? _timer;
  ui.FlutterView? _view;
  ModalRoute<dynamic>? _route;
  bool _tickerEnabled = true;
  bool _failed = false;
  bool _busy = false;
  bool _ready = false;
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
      _ready = false;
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
          _fallback();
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
        _fallback();
      } else {
        final ready = status == 1;
        if (ready != _ready) setState(() => _ready = ready);
      }
    } catch (_) {
      if (mounted && generation == _generation) _fallback();
    } finally {
      _busy = false;
    }
  }

  void _fallback() {
    _timer?.cancel();
    final id = _id;
    _id = null;
    if (id != null) unawaited(_close(widget.channel, id));
    setState(() {
      _failed = true;
      _ready = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    if (!_enabled || _failed) return widget.fallback;
    _afterFrame();
    return Column(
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
              TextButton.icon(
                onPressed: widget.onOpenWithDefaultApplication,
                icon: const Icon(AleraIcons.external, size: 16),
                label: Text(context.tr('Open with Default Application')),
              ),
            ],
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: Listener(
            key: _viewport,
            behavior: HitTestBehavior.opaque,
            child: ColoredBox(
              color: AleraTokens.bg,
              child: Center(
                child: _ready
                    ? const SizedBox.shrink()
                    : const CircularProgressIndicator(),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
