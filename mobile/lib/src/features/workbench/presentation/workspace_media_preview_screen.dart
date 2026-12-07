import 'dart:async';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:just_audio/just_audio.dart';
import 'package:logging/logging.dart';
import 'package:path_provider/path_provider.dart';
import 'package:video_player/video_player.dart';

/// Playback never receives a Host URL or credentials. A bounded, explicitly
/// requested file is held in an app-private temporary directory for this route.
class WorkspaceMediaPreviewScreen extends ConsumerStatefulWidget {
  const WorkspaceMediaPreviewScreen({
    super.key,
    required this.hostId,
    required this.entry,
    required this.read,
    required this.isCurrent,
  });

  final String hostId;
  final MobileWorkspaceDirectoryEntry entry;
  final WorkspaceMediaRead read;
  final bool Function() isCurrent;

  @override
  ConsumerState<WorkspaceMediaPreviewScreen> createState() =>
      _WorkspaceMediaPreviewScreenState();
}

class _WorkspaceMediaPreviewScreenState
    extends ConsumerState<WorkspaceMediaPreviewScreen>
    with WidgetsBindingObserver {
  static final _logger = Logger('WorkspaceMediaPreview');
  WorkspaceMediaPreview? _preview;
  AudioPlayer? _audio;
  VideoPlayerController? _video;
  Timer? _scopeGuard;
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

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    // Also fence folder-generation changes that do not replace the connection.
    _scopeGuard = Timer.periodic(const Duration(milliseconds: 400), (_) {
      if (!_current) _invalidate();
    });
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
  ) async {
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

  void _retirePlayer() {
    final preview = _preview;
    final audio = _audio;
    final video = _video;
    _preview = null;
    _audio = null;
    _video = null;
    unawaited(_release(preview, audio, video));
  }

  void _invalidate() {
    if (!mounted || _closing || _invalidated) return;
    _scopeGuard?.cancel();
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
    _scopeGuard?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    _retirePlayer();
    super.dispose();
  }

  Future<void> _load() async {
    if (!_current || _loading || _preview != null || !_supportedPlatform) {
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
    AudioPlayer? audio;
    VideoPlayerController? video;
    try {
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
      if (!current()) return;
      if (preview.format.video) {
        video = VideoPlayerController.file(preview.file);
        await video.initialize();
        if (!video.value.isInitialized || video.value.hasError) {
          throw StateError('Video decoder unavailable.');
        }
      } else {
        audio = AudioPlayer();
        await audio.setFilePath(preview.file.path);
      }
      if (!current()) return;
      setState(() {
        _preview = preview;
        _audio = audio;
        _video = video;
      });
      preview = null;
      audio = null;
      video = null;
    } on Object {
      if (current()) {
        setState(
          () => _error = 'Media could not be loaded. Refresh the folder if it changed, or try a supported codec.',
        );
      }
    } finally {
      await _release(preview, audio, video);
      if (mounted && !_closing) setState(() => _loading = false);
    }
  }

  void _cancel() {
    if (!_loading) return;
    setState(() {
      _epoch++;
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
    return '$minutes:${(seconds % 60).toString().padLeft(2, '0')}';
  }

  Widget _controls({
    required Duration position,
    required Duration duration,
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
        Slider(
          value: value,
          max: total > 0 ? total.toDouble() : 1,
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
              Text(_time(duration)),
            ],
          ),
        ),
        IconButton.filled(
          iconSize: 32,
          tooltip: playing ? 'Pause' : 'Play',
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
            _controls(
              position: position.data ?? Duration.zero,
              duration: player.duration ?? Duration.zero,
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

  Widget _videoView(VideoPlayerController player) =>
      ValueListenableBuilder<VideoPlayerValue>(
        valueListenable: player,
        builder: (context, value, _) {
          if (value.hasError) {
            return const Center(
              child: Text('The device cannot decode this video.'),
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
              _controls(
                position: value.position,
                duration: value.duration,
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
            Text('$size MiB · ${_format?.extension.toUpperCase() ?? 'Media'}'),
            const SizedBox(height: 8),
            if (!_supportedPlatform)
              const Text('Media playback is available on Android and iOS.')
            else if (widget.entry.sizeBytes > maxWorkspaceMediaPreviewBytes)
              const Text('Media preview is limited to 16 MiB.')
            else if (widget.entry.sizeBytes <= 0 || _format == null)
              const Text('This file cannot be previewed.')
            else if (_loading) ...[
              LinearProgressIndicator(
                value: _received / widget.entry.sizeBytes,
              ),
              const SizedBox(height: 8),
              Text(
                _received == widget.entry.sizeBytes
                    ? 'Preparing player…'
                    : 'Downloading preview… ${(_received * 100 / widget.entry.sizeBytes).floor()}%',
              ),
              TextButton(onPressed: _cancel, child: const Text('Cancel')),
            ] else ...[
              const Text(
                'Downloads this file to a temporary preview on your device. '
                'Playback does not start automatically.',
                textAlign: TextAlign.center,
              ),
              const SizedBox(height: 12),
              FilledButton.icon(
                key: const ValueKey('load-workspace-media-preview'),
                onPressed: _current ? _load : null,
                icon: const Icon(Icons.play_circle_outline),
                label: Text(_error == null ? 'Load preview' : 'Retry preview'),
              ),
            ],
            if (_error != null) Text(_error!, textAlign: TextAlign.center),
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
      ),
      body: SafeArea(
        child: !_current
            ? const Center(
                child: Text('Connection or folder changed. Reopen the media.'),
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
                  if (_preview != null) ...[
                    if (_error != null)
                      Text(_error!, textAlign: TextAlign.center),
                    Padding(
                      padding: const EdgeInsets.all(12),
                      child: Text(
                        'Temporary local preview',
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
