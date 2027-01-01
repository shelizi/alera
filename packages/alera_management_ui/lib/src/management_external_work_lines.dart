import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_colors.dart';
import 'management_localizations.dart';

const _shownRiskFiles = 3;

/// What a card says about work of an external Agent.
class ManagementExternalWorkLines extends StatefulWidget {
  const ManagementExternalWorkLines(this.worker, {super.key, this.now});

  final ManagementAssignment worker;

  /// For tests.
  final DateTime Function()? now;

  @override
  State<ManagementExternalWorkLines> createState() =>
      _ManagementExternalWorkLinesState();
}

class _ManagementExternalWorkLinesState
    extends State<ManagementExternalWorkLines> {
  Timer? _tick;

  @override
  void initState() {
    super.initState();
    _schedule();
  }

  @override
  void didUpdateWidget(ManagementExternalWorkLines oldWidget) {
    super.didUpdateWidget(oldWidget);
    _schedule();
  }

  /// The minutes left change without the Host saying so.
  void _schedule() {
    final counting =
        widget.worker.external?.leaseExpiresAt != null &&
        widget.worker.state == ManagementAssignmentState.running;
    if (!counting) {
      _tick?.cancel();
      _tick = null;
    } else {
      _tick ??= Timer.periodic(
        const Duration(seconds: 30),
        (_) => setState(() {}),
      );
    }
  }

  @override
  void dispose() {
    _tick?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final work = widget.worker.external;
    if (work == null) return const SizedBox.shrink();
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final warning = muted?.copyWith(color: ManagementColors.waiting);
    final state = widget.worker.state;
    final open =
        state == ManagementAssignmentState.preparing ||
        state == ManagementAssignmentState.running ||
        state == ManagementAssignmentState.needsInput;
    // A claim that ran out since the Host was last asked is no claim.
    final lease = state == ManagementAssignmentState.running
        ? work.leaseExpiresAt
        : null;
    final lapsed =
        lease != null && !lease.isAfter((widget.now ?? DateTime.now)());
    final claimed = work.claimed && !lapsed;
    final until = claimed ? lease : null;
    final minutes = until == null
        ? null
        : (until.difference((widget.now ?? DateTime.now)()).inSeconds / 60)
              .ceil();
    final wake = work.wake?.state;
    final files = work.riskPaths;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          [
            if (work.number case final number?) '#$number',
            if (work.agentName.isNotEmpty) work.agentName,
            if (open)
              managementText(
                context,
                claimed ? 'Claimed' : 'Waiting To Be Claimed',
              ),
            if (work.unreadMessages > 0)
              managementText(context, 'Unread by the Agent: {count}', {
                'count': work.unreadMessages,
              }),
          ].join(' · '),
          style: muted,
        ),
        if (minutes != null && minutes > 0)
          Text(
            managementText(
              context,
              'Taken back if there is no activity for {minutes} min.',
              {'minutes': minutes},
            ),
            style: muted,
          ),
        if (open && !claimed && (wake == 'queued' || wake == 'sending'))
          Text(
            managementText(context, 'Sending the wake message…'),
            style: muted,
          ),
        if (open && !claimed && (wake == 'failed' || wake == 'uncertain'))
          Text(
            managementText(
              context,
              'The wake message may not have arrived. Use Dispatch Now.',
            ),
            style: warning,
          ),
        if (work.riskPathsPending)
          Text(
            managementText(context, 'Still checking which files it changed…'),
            style: muted,
          ),
        if (files.isNotEmpty)
          Text(
            managementText(
              context,
              'Changed build or script files, check them before running: {files}',
              {
                'files': [
                  ...files.take(_shownRiskFiles),
                  if (files.length > _shownRiskFiles)
                    '+${files.length - _shownRiskFiles}',
                ].join(', '),
              },
            ),
            key: const ValueKey('management-external-risk'),
            style: warning,
          ),
      ],
    );
  }
}

/// Copies the sentence that sends the Agent to this work, for the user to paste.
class ManagementDispatchNowButton extends StatefulWidget {
  const ManagementDispatchNowButton({
    super.key,
    required this.command,
    required this.touch,
  });

  final Future<String> Function() command;
  final bool touch;

  @override
  State<ManagementDispatchNowButton> createState() =>
      _ManagementDispatchNowButtonState();
}

class _ManagementDispatchNowButtonState
    extends State<ManagementDispatchNowButton> {
  String _label = 'Dispatch Now';
  bool _busy = false;
  Timer? _back;

  Future<void> _copy() async {
    setState(() => _busy = true);
    var label = 'Copied, Paste It To The Agent';
    try {
      await Clipboard.setData(ClipboardData(text: await widget.command()));
    } catch (_) {
      label = 'Could Not Copy';
    }
    if (!mounted) return;
    setState(() {
      _label = label;
      _busy = false;
    });
    _back?.cancel();
    _back = Timer(const Duration(seconds: 4), () {
      if (mounted) setState(() => _label = 'Dispatch Now');
    });
  }

  @override
  void dispose() {
    _back?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => TextButton(
    key: const ValueKey('management-dispatch-now'),
    style: TextButton.styleFrom(
      visualDensity: widget.touch
          ? VisualDensity.standard
          : VisualDensity.compact,
      padding: const EdgeInsets.symmetric(horizontal: 8),
      minimumSize: widget.touch ? const Size(44, 44) : const Size(0, 32),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: Theme.of(context).textTheme.labelMedium,
    ),
    onPressed: _busy ? null : _copy,
    child: Text(managementText(context, _label)),
  );
}
