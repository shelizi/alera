import 'dart:async';
import 'dart:math';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_bot_labels.dart';
import 'management_localizations.dart';
import 'management_native_problem.dart';
import 'management_rooms_controller.dart';

final _compact = TextButton.styleFrom(
  minimumSize: const Size(0, 32),
  padding: const EdgeInsets.symmetric(horizontal: 8),
  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
);

/// What helps when no Agent can lead the group chat: what is wrong with each
/// program, the commands against it, and a look right away.
class ManagementLeadHelp extends StatelessWidget {
  const ManagementLeadHelp({
    super.key,
    required this.message,
    required this.problems,
    this.touch = false,
    this.check,
    this.onCheck,
    this.onRun,
  });
  final String message;
  final List<ManagementJson> problems;

  /// Whether a keyboard may cover half of the screen.
  final bool touch;
  final ManagementLeadLook? check;
  final VoidCallback? onCheck;

  /// Nothing is installed without a click, and the user sees it run.
  final Future<void> Function(
    BuildContext context,
    String title,
    String command,
  )?
  onRun;

  @override
  Widget build(BuildContext context) {
    final checking = check == .checking;
    final height = MediaQuery.sizeOf(context).height;
    // The keyboard leaves room only for what is wrong.
    final typing = touch && View.of(context).viewInsets.bottom > 0;
    return Padding(
      key: const Key('management-lead-help'),
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
      // The messages keep their place on a small screen, also with large text.
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: min(280, height * 0.4)),
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              // The button takes the next line where it does not fit.
              SizedBox(
                width: double.infinity,
                child: Wrap(
                  alignment: WrapAlignment.spaceBetween,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    ManagementText(
                      message,
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                    if (onCheck != null && !typing)
                      TextButton(
                        key: const Key('management-lead-check'),
                        style: _compact,
                        onPressed: checking ? null : onCheck,
                        child: ManagementText(
                          checking ? 'Checking...' : 'Check Again',
                        ),
                      ),
                  ],
                ),
              ),
              if (!typing) ...[
                for (final problem in problems) ..._help(context, problem),
                if (check == .nothing)
                  const ManagementText('Checked again. No Agent is ready yet.'),
              ],
            ],
          ),
        ),
      ),
    );
  }

  List<Widget> _help(BuildContext context, ManagementJson problem) => [
    ManagementNativeProblem(
      problem: problem,
      agent: _name(problem),
      showsCommand: false,
    ),
    for (final (index, (text, command)) in _steps(problem).indexed)
      _Step(
        key: ValueKey('${problem['provider']}-$index-$command'),
        text: text,
        command: command,
        onRun: switch (onRun) {
          final run? => () async {
            await run(context, _name(problem), command);
            onCheck?.call();
          },
          null => null,
        },
      ),
  ];

  static String _name(ManagementJson problem) =>
      managementBotProviderName(problem['provider'] as String?);

  /// What to run, in this order. Whoever only updates is signed in already.
  static List<(String, String)> _steps(ManagementJson problem) => [
    if (problem['command'] case final String command)
      (ManagementNativeProblem.commandText(problem), command),
    if ((problem['problem'], problem['program']) case (
      'missing' || 'broken',
      final String program,
    ))
      ('Then sign in. Run this and follow its steps: {command}', program),
  ];
}

class _Step extends StatefulWidget {
  const _Step({
    super.key,
    required this.text,
    required this.command,
    required this.onRun,
  });
  final String text;
  final String command;
  final VoidCallback? onRun;

  @override
  State<_Step> createState() => _StepState();
}

class _StepState extends State<_Step> {
  bool _copied = false;

  void _copy() {
    unawaited(Clipboard.setData(ClipboardData(text: widget.command)));
    setState(() => _copied = true);
  }

  @override
  Widget build(BuildContext context) => Wrap(
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: 4,
    children: [
      SelectableText(
        managementText(context, widget.text, {'command': widget.command}),
      ),
      // Both stay on one line.
      Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          TextButton(
            style: _compact,
            onPressed: _copy,
            child: ManagementText(_copied ? 'Copied' : 'Copy Command'),
          ),
          if (widget.onRun case final run?)
            TextButton(
              style: _compact,
              onPressed: run,
              child: const ManagementText('Run in Terminal'),
            ),
        ],
      ),
    ],
  );
}
