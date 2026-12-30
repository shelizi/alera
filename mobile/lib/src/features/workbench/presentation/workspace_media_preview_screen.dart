import 'dart:async';
import 'dart:io';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_stream.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_current_scope_guard.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:just_audio/just_audio.dart';
import 'package:logging/logging.dart';
import 'package:path_provider/path_provider.dart';
import 'package:video_player/video_player.dart';

/// Playback never receives a Host URL or credentials. Small files use a
/// private temporary file; larger files use a scoped loopback byte stream.
class WorkspaceMediaPreviewScreen extends ConsumerStatefulWidget {
  const WorkspaceMediaPreviewScreen({
    super.key,
    required this.hostId,
    required this.entry,
    required this.read,
    required this.isCurrent,
    this.onExport,
  });

  final String hostId;
  final MobileWorkspaceDirectoryEntry entry;
  final WorkspaceMediaRead read;
  final bool Function() isCurrent;
  final Future<void> Function()? onExport;

  @override
  ConsumerState<WorkspaceMediaPreviewScreen> createState() =>
      _WorkspaceMediaPreviewScreenState();
}

class _WorkspaceMediaPreviewScreenState
    extends ConsumerState<WorkspaceMediaPreviewScreen>
    with
        WidgetsBindingObserver,
        MobileCurrentScopeGuard<WorkspaceMediaPreviewScreen> {
  static final _logger = Logger('WorkspaceMediaPreview');
  WorkspaceMediaPreview? _preview;
  WorkspaceMediaStream? _stream;
  WorkspaceMediaStream? _pendingStream;
  AudioPlayer? _audio;
  VideoPlayerController? _video;
  int _epoch = 0;
  int _received = 0;
  bool _loading = false;
  bool _invalidated = false;
  bool _closing = false;
  String? _error;
  double? _scrub;

  bool get _current =>
      mounted && !_closing && !_invalidated && widget.isCurrent();
  bool get _supportedPlatform => Platform.isAndroid || Platform.isIOS;
  WorkspaceMediaFormat? get _format =>
      WorkspaceMediaFormat.forPath(widget.entry.relativePath);
  bool get _usesStreaming =>
      widget.entry.sizeBytes > maxWorkspaceMediaPreviewBytes;
  bool get _ready => _preview != null || _stream != null;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    // Also fence folder-generation changes that do not replace the connection.
    watchCurrentScope(
      isCurrent: () => widget.isCurrent(),
      onScopeLost: _invalidate,
    );
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state != AppLifecycleState.resumed) unawaited(_pause());
  }

  Future<void> _pause() async {
    try {
      await _audio?.pause();
      await _video?.pause();
    } on Object {
      // A player may already have been retired by a connection change.
    }
  }

  Future<void> _release(
    WorkspaceMediaPreview? preview,
    AudioPlayer? audio,
    VideoPlayerController? video,
    WorkspaceMediaStream? stream,
  ) async {
    await _closeStream(stream);
    try {
      await audio?.dispose();
    } on Object {
      _logger.warning('Could not dispose audio preview player.');
    }
    try {
      await video?.dispose();
    } on Object {
      _logger.warning('Could not dispose video preview player.');
    }
    try {
      await preview?.dispose();
    } on Object {
      _logger.warning('Could not clean media preview temporary file.');
    }
  }

  Future<void> _closeStream(WorkspaceMediaStream? stream) async {
    try {
      await stream?.dispose();
    } on Object {
      _logger.warning('Could not retire media stream.');
    }
  }

  void _cancelPendingStream() {
    final pending = _pendingStream;
    _pendingStream = null;
    unawaited(_closeStream(pending));
  }

  void _retirePlayer() {
    final preview = _preview;
    final stream = _stream;
    final audio = _audio;
    final video = _video;
    _preview = null;
    _stream = null;
    _audio = null;
    _video = null;
    _cancelPendingStream();
    unawaited(_release(preview, audio, video, stream));
  }

  void _invalidate() {
    if (!mounted || _closing || _invalidated) return;
    stopWatchingCurrentScope();
    setState(() {
      _invalidated = true;
      _epoch++;
      _scrub = null;
      _retirePlayer();
    });
  }

  @override
  void dispose() {
    _closing = true;
    _epoch++;
    WidgetsBinding.instance.removeObserver(this);
    _retirePlayer();
    super.dispose();
  }

  Future<void> _load() async {
    if (!_current ||
        _loading ||
        _ready ||
        !_supportedPlatform ||
        widget.entry.sizeBytes > maxWorkspaceMediaStreamBytes) {
      return;
    }
    final epoch = ++_epoch;
    bool current() => _current && epoch == _epoch;
    setState(() {
      _loading = true;
      _received = 0;
      _error = null;
    });
    WorkspaceMediaPreview? preview;
    WorkspaceMediaStream? stream;
    AudioPlayer? audio;
    VideoPlayerController? video;
    try {
      if (_usesStreaming) {
        stream = await WorkspaceMediaStream.open(
          entry: widget.entry,
          read: widget.read,
          isCurrent: current,
          onFailure: () {
            if (!current()) return;
            setState(() {
              _epoch++;
              _retirePlayer();
              _error = 'Media stream interrupted. Refresh the folder or retry.';
            });
          },
        );
        if (!current()) return;
        _pendingStream = stream;
      } else {
        final root = await getTemporaryDirectory();
        if (!current()) return;
        preview = await downloadWorkspaceMediaPreview(
          entry: widget.entry,
          temporaryRoot: root,
          read: widget.read,
          isCurrent: current,
          onProgress: (received, _) {
            if (current()) setState(() => _received = received);
          },
        );
      }
      if (!current()) return;
      if (_format!.video) {
        video = stream == null
            ? VideoPlayerController.file(preview!.file)
            : VideoPlayerController.networkUrl(stream.uri);
        await video.initialize().timeout(const Duration(seconds: 30));
        if (!video.value.isInitialized || video.value.hasError) {
          throw StateError('Video decoder unavailable.');
        }
      } else {
        audio = AudioPlayer();
        if (stream == null) {
          await audio
              .setFilePath(preview!.file.path)
              .timeout(const Duration(seconds: 30));
        } else {
          await audio
              .setUrl(stream.uri.toString())
              .timeout(const Duration(seconds: 30));
        }
      }
      if (!current()) return;
      setState(() {
        _preview = preview;
        _stream = stream;
        _pendingStream = null;
        _audio = audio;
        _video = video;
      });
      preview = null;
      stream = null;
      audio = null;
      video = null;
    } on Object {
      if (current()) {
        setState(
          () => _error = 'Media could not be loaded. Refresh the folder if it changed, or try a supported codec.',
        );
      }
    } finally {
      if (identical(_pendingStream, stream)) _pendingStream = null;
      await _release(preview, audio, video, stream);
      if (mounted && !_closing) setState(() => _loading = false);
    }
  }

  void _cancel() {
    if (!_loading) return;
    setState(() {
      _epoch++;
      _cancelPendingStream();
      _error = 'Preview cancelled.';
    });
  }

  Future<void> _control(Future<void> Function() command) async {
    if (!_current) {
      _invalidate();
      return;
    }
    try {
      await command();
    } on Object {
      if (_current) {
        setState(() => _error = 'Playback unavailable for this media.');
      }
    }
  }

  String _time(Duration duration) {
    final seconds = duration.inSeconds.clamp(0, 359999);
    final minutes = seconds ~/ 60;
    if (minutes >= 60) {
      return '${minutes ~/ 60}:${(minutes % 60).toString().padLeft(2, '0')}:${(seconds % 60).toString().padLeft(2, '0')}';
    }
    return '$minutes:${(seconds % 60).toString().padLeft(2, '0')}';
  }

  Widget _controls({
    required Duration position,
    required Duration duration,
    required Duration buffered,
    required bool buffering,
    required bool playing,
    required Future<void> Function() toggle,
    required Future<void> Function(Duration) seek,
  }) {
    final total = duration.inMilliseconds;
    final value = (_scrub ?? position.inMilliseconds.toDouble())
        .clamp(0.0, total > 0 ? total.toDouble() : 1.0)
        .toDouble();
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (buffering) ...[
          const LinearProgressIndicator(),
          const SizedBox(height: 6),
          const MobileText(
            'Buffering media…',
            key: ValueKey('workspace-media-buffering'),
          ),
        ],
        Slider(
          value: value,
          max: total > 0 ? total.toDouble() : 1,
          secondaryTrackValue: total > 0
              ? buffered.inMilliseconds.clamp(0, total).toDouble()
              : null,
          label: _time(Duration(milliseconds: value.round())),
          onChanged: total > 0 && _current
              ? (next) => setState(() => _scrub = next)
              : null,
          onChangeEnd: total > 0 && _current
              ? (next) {
                  setState(() => _scrub = null);
                  unawaited(
                    _control(() => seek(Duration(milliseconds: next.round()))),
                  );
                }
              : null,
        ),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 20),
          child: Row(
            children: [
              Text(_time(Duration(milliseconds: value.round()))),
              const Spacer(),
              Text(total > 0 ? _time(duration) : '—'),
            ],
          ),
        ),
        IconButton.filled(
          iconSize: 32,
          tooltip: mobileText(context, playing ? 'Pause' : 'Play'),
          onPressed: _current ? () => unawaited(_control(toggle)) : null,
          icon: Icon(playing ? Icons.pause_rounded : Icons.play_arrow_rounded),
        ),
      ],
    );
  }

  Widget _audioView(AudioPlayer player) => StreamBuilder<PlayerState>(
    stream: player.playerStateStream,
    initialData: player.playerState,
    builder: (context, state) => StreamBuilder<Duration>(
      stream: player.positionStream,
      initialData: player.position,
      builder: (context, position) {
        final completed = player.processingState == ProcessingState.completed;
        return Column(
          children: [
            const Expanded(
              child: Center(child: Icon(Icons.audiotrack, size: 72)),
            ),
            if (player.duration case final duration?)
              Text(
                mobileText(context, 'Duration: {duration}', {
                  'duration': _time(duration),
                }),
                key: const ValueKey('workspace-media-duration'),
              ),
            _controls(
              position: position.data ?? Duration.zero,
              duration: player.duration ?? Duration.zero,
              buffered: player.bufferedPosition,
              buffering: player.processingState == ProcessingState.buffering,
              playing: player.playing && !completed,
              toggle: () async {
                if (player.playing && !completed) {
                  await player.pause();
                } else {
                  if (completed) await player.seek(Duration.zero);
                  if (_current) await player.play();
                }
              },
              seek: player.seek,
            ),
          ],
        );
      },
    ),
  );

  Widget _videoView(
    VideoPlayerController player,
  ) => ValueListenableBuilder<VideoPlayerValue>(
    valueListenable: player,
    builder: (context, value, _) {
      if (value.hasError) {
        return const Center(
          child: MobileText('The device cannot decode this video.'),
        );
      }
      return Column(
        children: [
          Expanded(
            child: Center(
              child: AspectRatio(
                aspectRatio: value.aspectRatio,
                child: VideoPlayer(player),
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: Text(
              [
                if (value.size.width.isFinite &&
                    value.size.height.isFinite &&
                    value.size.width > 0 &&
                    value.size.height > 0)
                  '${value.size.width.round()} × ${value.size.height.round()} px',
                if (value.duration > Duration.zero)
                  mobileText(context, 'Duration: {duration}', {
                    'duration': _time(value.duration),
                  }),
              ].join(' · '),
              textAlign: TextAlign.center,
              key: const ValueKey('workspace-media-duration'),
            ),
          ),
          _controls(
            position: value.position,
            duration: value.duration,
            buffered: value.buffered
                .where(
                  (range) =>
                      range.start <= value.position &&
                      range.end >= value.position,
                )
                .fold<Duration>(
                  value.position,
                  (end, range) => range.end > end ? range.end : end,
                ),
            buffering: value.isBuffering,
            playing: value.isPlaying,
            toggle: () async {
              if (value.isPlaying) {
                await player.pause();
              } else {
                if (value.isCompleted) await player.seekTo(Duration.zero);
                if (_current) await player.play();
              }
            },
            seek: player.seekTo,
          ),
        ],
      );
    },
  );

  Widget _idle() {
    final size = (widget.entry.sizeBytes / (1024 * 1024)).toStringAsFixed(2);
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(20),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Icon(
              _format?.video == true ? Icons.movie_outlined : Icons.audiotrack,
              size: 64,
            ),
            const SizedBox(height: 12),
            Text(
              '$size MiB · ${_format?.extension.toUpperCase() ?? mobileText(context, 'Media')}',
            ),
            const SizedBox(height: 8),
            if (!_supportedPlatform)
              const MobileText(
                'Media playback is available on Android and iOS.',
              )
            else if (widget.entry.sizeBytes > maxWorkspaceMediaStreamBytes)
              const MobileText('Media streaming is limited to 1 GiB per file.')
            else if (widget.entry.sizeBytes <= 0 || _format == null)
              const MobileText('This file cannot be previewed.')
            else if (_loading) ...[
              LinearProgressIndicator(
                value: _usesStreaming
                    ? null
                    : _received / widget.entry.sizeBytes,
              ),
              const SizedBox(height: 8),
              Text(
                _usesStreaming
                    ? mobileText(context, 'Preparing media stream…')
                    : _received == widget.entry.sizeBytes
                    ? mobileText(context, 'Preparing player…')
                    : mobileText(context, 'Downloading preview… {percent}%', {
                        'percent': (_received * 100 / widget.entry.sizeBytes)
                            .floor(),
                      }),
              ),
              TextButton(onPressed: _cancel, child: const MobileText('Cancel')),
            ] else ...[
              MobileText(
                _usesStreaming
                    ? 'Streams only the requested parts of this file from the Host. Playback does not start automatically.'
                    : 'Downloads this file to a temporary preview on your device. Playback does not start automatically.',
                textAlign: TextAlign.center,
              ),
              const SizedBox(height: 12),
              FilledButton.icon(
                key: const ValueKey('load-workspace-media-preview'),
                onPressed: _current ? _load : null,
                icon: const Icon(Icons.play_circle_outline),
                label: MobileText(
                  _error == null ? 'Load preview' : 'Retry preview',
                ),
              ),
            ],
            if (_error != null)
              MobileText(_error!, textAlign: TextAlign.center),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(hostConnectionControllerProvider(widget.hostId), (_, _) {
      if (!_current) _invalidate();
    });
    final audio = _audio;
    final video = _video;
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.entry.name, overflow: TextOverflow.ellipsis),
        actions: [
          if (widget.onExport != null)
            IconButton(
              tooltip: mobileText(context, 'Download / export file'),
              icon: const Icon(Icons.download),
              onPressed: _current && !_loading
                  ? () async {
                      await _pause();
                      if (_current) await widget.onExport!();
                    }
                  : null,
            ),
        ],
      ),
      body: SafeArea(
        child: !_current
            ? const Center(
                child: MobileText(
                  'Connection or folder changed. Reopen the media.',
                ),
              )
            : Column(
                children: [
                  Expanded(
                    child: audio != null
                        ? _audioView(audio)
                        : video != null
                        ? _videoView(video)
                        : _idle(),
                  ),
                  if (_ready) ...[
                    if (_error != null)
                      MobileText(_error!, textAlign: TextAlign.center),
                    Padding(
                      padding: const EdgeInsets.all(12),
                      child: MobileText(
                        _usesStreaming
                            ? 'Streaming from Host · no complete local file'
                            : 'Temporary local preview',
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                    ),
                  ],
                ],
              ),
      ),
    );
  }
}
