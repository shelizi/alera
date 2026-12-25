import 'dart:async';

import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_transcript_line.dart';
import 'management_transcript_rows.dart';

/// How long a turn runs or ran, directly below the message that began it. It
/// opens what a finished turn hides.
class ManagementTurnBar extends StatefulWidget {
  const ManagementTurnBar({
    super.key,
    required this.state,
    required this.touch,
    this.startedAt,
    this.elapsed,
    this.open,
    this.onTap,
  });
  final ManagementTurnState state;
  final bool touch;

  /// Of a running turn. Null until the Host has reported it.
  final DateTime? startedAt;
  final Duration? elapsed;

  /// Null when there is nothing to open.
  final bool? open;
  final VoidCallback? onTap;

  @override
  State<ManagementTurnBar> createState() => _ManagementTurnBarState();
}

class _ManagementTurnBarState extends State<ManagementTurnBar> {
  Timer? _clock;

  void _watch() {
    final running = widget.startedAt != null;
    if (running == (_clock != null)) return;
    _clock?.cancel();
    _clock = running
        ? Timer.periodic(const Duration(seconds: 1), (_) => setState(() {}))
        : null;
  }

  @override
  void initState() {
    super.initState();
    _watch();
  }

  @override
  void didUpdateWidget(covariant ManagementTurnBar oldWidget) {
    super.didUpdateWidget(oldWidget);
    _watch();
  }

  @override
  void dispose() {
    _clock?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final started = widget.startedAt;
    final elapsed = started == null
        ? widget.elapsed
        : DateTime.now().difference(started);
    final (timed, plain) = switch (widget.state) {
      ManagementTurnState.running => ('Working for {duration}', 'Working…'),
      ManagementTurnState.done => ('Worked for {duration}', 'Show work'),
      ManagementTurnState.interrupted => (
        'Interrupted after {duration}',
        'Interrupted',
      ),
      ManagementTurnState.failed => ('Failed after {duration}', 'Failed'),
    };
    return ManagementTranscriptLine(
      label: elapsed == null
          ? managementText(context, plain)
          : managementText(context, timed, {
              'duration': managementDuration(elapsed),
            }),
      touch: widget.touch && widget.onTap != null,
      open: widget.open,
      onTap: widget.onTap,
    );
  }
}
