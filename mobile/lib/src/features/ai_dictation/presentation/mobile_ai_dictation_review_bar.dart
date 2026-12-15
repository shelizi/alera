import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_state.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const MobileAiDictationReviewBar({
  super.key,
  required final String hostId,
  required final String targetKey,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final provider = mobileAiDictationControllerProvider(hostId, targetKey);
    final state = ref.watch(provider);
    if (state.stage == MobileAiDictationStage.idle) {
      return const SizedBox.shrink();
    }
    final notifier = ref.read(provider.notifier);
    return _RecordingBar(
      state: state,
      onStop: notifier.stop,
      onPlayPause: notifier.playPause,
      onSeek: notifier.seek,
      onTranscribe: notifier.transcribe,
      onRemove: notifier.removeRecording,
      onCancel: notifier.cancel,
    );
  }
}

class const _RecordingBar({
  required final MobileAiDictationState state,
  required final Future<void> Function() onStop,
  required final Future<void> Function() onPlayPause,
  required final Future<void> Function(Duration position) onSeek,
  required final Future<void> Function() onTranscribe,
  required final Future<void> Function() onRemove,
  required final Future<void> Function() onCancel,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final processing =
        state.stage == MobileAiDictationStage.transcribing ||
        state.stage == MobileAiDictationStage.improving;
    return Container(
      margin: const EdgeInsets.only(bottom: AleraTokens.space8),
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space8,
        vertical: AleraTokens.space4,
      ),
      decoration: BoxDecoration(
        color: AleraTokens.surfaceVariant,
        borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
        border: Border.all(color: AleraTokens.border),
      ),
      child: Column(
        mainAxisSize: .min,
        children: <Widget>[
          LayoutBuilder(
            builder: (context, constraints) {
              final controls = <Widget>[
                if (state.stage == MobileAiDictationStage.recording)
                  IconButton(
                    tooltip: mobileText(context, 'Stop Recording'),
                    onPressed: () => unawaited(onStop()),
                    icon: const Icon(Icons.stop),
                  )
                else if (state.hasRecording) ...[
                  IconButton(
                    tooltip: mobileText(
                      context,
                      state.stage == MobileAiDictationStage.playing
                          ? 'Pause Recording'
                          : 'Play Recording',
                    ),
                    onPressed: () => unawaited(onPlayPause()),
                    icon: Icon(
                      state.stage == MobileAiDictationStage.playing
                          ? Icons.pause
                          : Icons.play_arrow,
                    ),
                  ),
                  IconButton(
                    tooltip: mobileText(context, 'Remove Recording'),
                    onPressed: () => unawaited(onRemove()),
                    icon: const Icon(Icons.delete_outline),
                  ),
                  FilledButton.icon(
                    onPressed: () => unawaited(onTranscribe()),
                    icon: const Icon(
                      Icons.auto_awesome,
                      size: AleraTokens.space16,
                    ),
                    label: const MobileText('Transcribe'),
                  ),
                ] else if (processing)
                  TextButton(
                    onPressed: () => unawaited(onCancel()),
                    child: const MobileText('Cancel'),
                  ),
              ];
              final status = Row(
                children: [
                  Icon(
                    state.stage == MobileAiDictationStage.recording
                        ? Icons.fiber_manual_record
                        : processing
                        ? Icons.auto_awesome
                        : Icons.graphic_eq,
                    color: state.stage == MobileAiDictationStage.recording
                        ? AleraTokens.error
                        : AleraTokens.foregroundMuted,
                    size: AleraTokens.space16,
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Flexible(
                    flex: 2,
                    child: Text(
                      processing
                          ? state.stage == MobileAiDictationStage.improving
                                ? mobileText(context, 'Improving Transcript…')
                                : mobileText(context, 'Transcribing Recording…')
                          : '${_formatDuration(state.hasRecording ? state.playbackPosition : state.elapsed)}${state.segmentCount > 1 ? ' · ${mobileText(context, '{count} segments', {'count': state.segmentCount})}' : ''}',
                      maxLines: 3,
                      overflow: TextOverflow.ellipsis,
                      style: AleraTokens.monoStyle,
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Expanded(flex: 3, child: _progress()),
                ],
              );
              final actions = Wrap(
                alignment: WrapAlignment.end,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: controls,
              );
              if (constraints.maxWidth >= 540 &&
                  MediaQuery.textScalerOf(context).scale(14) <= 16) {
                return Row(
                  children: [
                    Expanded(child: status),
                    const SizedBox(width: 8),
                    actions,
                  ],
                );
              }
              // Recording actions must never squeeze the status/seek slider
              // into a negative width on a narrow phone.
              return Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  status,
                  Align(alignment: Alignment.centerRight, child: actions),
                ],
              );
            },
          ),
          if (state.warning case final warning?)
            Align(
              alignment: Alignment.centerLeft,
              child: Text(
                warning,
                style: Theme.of(context).textTheme.bodySmall
                    ?.copyWith(color: AleraTokens.warning),
              ),
            ),
        ],
      ),
    );
  }

  Widget _progress() {
    if (state.stage == MobileAiDictationStage.recording) {
      return ClipRRect(
        borderRadius: BorderRadius.circular(AleraTokens.radiusPill),
        child: LinearProgressIndicator(
          value: state.amplitude,
          minHeight: AleraTokens.space8,
          backgroundColor: AleraTokens.border,
        ),
      );
    }
    if (state.hasRecording) {
      final maximum = state.duration.inMilliseconds
          .toDouble()
          .clamp(1.0, double.infinity)
          .toDouble();
      return Slider(
        value: state.playbackPosition.inMilliseconds.toDouble().clamp(
          0,
          maximum,
        ),
        max: maximum,
        onChanged: (value) =>
            unawaited(onSeek(Duration(milliseconds: value.round()))),
      );
    }
    return const LinearProgressIndicator();
  }
}

String _formatDuration(Duration duration) {
  final minutes = duration.inMinutes;
  final seconds = duration.inSeconds.remainder(60).toString().padLeft(2, '0');
  return '$minutes:$seconds';
}
