import 'dart:async';
import 'dart:math' as math;

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_approval_frame.dart';
import 'management_localizations.dart';
import 'management_transcript_line.dart';

/// An Agent that asks to be allowed something. Only the user answers.
class ManagementRoomApprovalCard extends StatefulWidget {
  const ManagementRoomApprovalCard({
    super.key,
    required this.item,
    required this.approval,
    required this.count,
    required this.touch,
    required this.onAnswer,
    required this.onOpen,
  });
  final ManagementAssignment item;
  final ManagementWorkerApproval approval;

  /// How many Agents ask, with this one.
  final int count;
  final bool touch;
  final ValueChanged<bool> onAnswer;

  /// Leads to the Terminal of the Agent.
  final VoidCallback? onOpen;

  @override
  State<ManagementRoomApprovalCard> createState() =>
      _ManagementRoomApprovalCardState();
}

class _ManagementRoomApprovalCardState
    extends State<ManagementRoomApprovalCard> {
  /// A click meant for what was here before must not allow anything.
  bool _settled = false;
  late final Timer _wait = Timer(const Duration(milliseconds: 600), () {
    setState(() => _settled = true);
  });
  final _scroll = ScrollController();

  @override
  void initState() {
    super.initState();
    _wait;
  }

  @override
  void dispose() {
    _wait.cancel();
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final item = widget.item;
    final style = ManagementApprovalFrame.button(context, touch: widget.touch);
    return ManagementApprovalFrame(
      heading: Text(
        [
          managementText(context, '{name} asks for your permission', {
            'name': item.profileName,
          }),
          if (item.workspaceName.isNotEmpty) item.workspaceName,
          if (widget.count > 1)
            managementText(context, '{count} are waiting', {
              'count': widget.count,
            }),
        ].join(' · '),
        style: muted,
      ),
      scroll: _scroll,
      request: [
        SelectableText(
          widget.approval.title,
          style: managementBody(context).copyWith(fontWeight: FontWeight.w500),
        ),
        if (item.title.isNotEmpty)
          Text(
            item.title,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: muted,
          ),
        if (widget.approval.detail.isNotEmpty)
          Container(
            key: const Key('management-room-approval-detail'),
            margin: const EdgeInsets.only(top: 6),
            padding: const EdgeInsets.all(8),
            decoration: BoxDecoration(
              color: colors.surfaceContainerLowest,
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: colors.outlineVariant),
            ),
            child: SelectableText(
              widget.approval.detail,
              style: theme.textTheme.bodySmall?.copyWith(
                fontFamily: 'JetBrains Mono',
                height: 1.45,
              ),
            ),
          ),
      ],
      answers: [
        OutlinedButton(
          key: const Key('management-room-deny'),
          style: style,
          onPressed: () => widget.onAnswer(false),
          child: const ManagementText('Deny'),
        ),
        // Enter is pressed for many reasons, so it never allows.
        Shortcuts(
          shortcuts: const {
            SingleActivator(LogicalKeyboardKey.enter): DoNothingIntent(),
            SingleActivator(LogicalKeyboardKey.numpadEnter): DoNothingIntent(),
          },
          child: OutlinedButton(
            key: const Key('management-room-allow'),
            style: style,
            onPressed: _settled ? () => widget.onAnswer(true) : null,
            child: const ManagementText('Allow'),
          ),
        ),
        if (widget.onOpen case final open?)
          TextButton(
            style: style,
            onPressed: open,
            child: const ManagementText('Open Agent'),
          ),
      ],
    );
  }
}

/// The messages, or what covers them, with the [approval] below. A small window
/// keeps some of both.
class ManagementRoomArea extends StatelessWidget {
  const ManagementRoomArea({
    super.key,
    required this.children,
    required this.approval,
  });
  final List<Widget> children;
  final Widget? approval;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, size) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: Stack(fit: StackFit.expand, children: children),
        ),
        if (approval case final approval?)
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
            child: Align(
              heightFactor: 1,
              child: ConstrainedBox(
                constraints: BoxConstraints(
                  maxWidth: 760,
                  maxHeight: math.min(
                    320,
                    math.max(
                      size.maxHeight / 2,
                      math.min(200, size.maxHeight * 0.8),
                    ),
                  ),
                ),
                child: approval,
              ),
            ),
          ),
      ],
    ),
  );
}
