import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';
import 'management_file_access.dart';
import 'management_file_preview.dart';
import 'management_localizations.dart';
import 'management_middle_text.dart';
import 'management_remote_result_words.dart';
import 'management_remote_results_controller.dart';
import 'management_tool_detail_view.dart';
import 'management_transcript_line.dart';

/// One file of work on another computer, with its difference and its copy.
class ManagementRemoteResultRow extends StatelessWidget {
  const ManagementRemoteResultRow({
    super.key,
    required this.file,
    required this.controller,
    required this.computer,
    required this.touch,
  });
  final ManagementRemoteFileEntry file;
  final ManagementRemoteResultsController controller;
  final String computer;
  final bool touch;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final open = controller.open.contains(file.id);
    final at = file.path.lastIndexOf('/');
    final detail = controller.diffs[file.id];
    return Padding(
      key: ValueKey('management-remote-result-${file.id}'),
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Semantics(
            button: file.diff,
            expanded: file.diff ? open : null,
            child: InkWell(
              onTap: file.diff
                  ? () => unawaited(controller.toggle(file))
                  : null,
              borderRadius: BorderRadius.circular(6),
              child: ConstrainedBox(
                constraints: BoxConstraints(minHeight: touch ? 44 : 28),
                child: Row(
                  children: [
                    Icon(
                      Icons.insert_drive_file_outlined,
                      size: 14,
                      color: colors.onSurfaceVariant,
                    ),
                    const SizedBox(width: 6),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Text(file.name, style: managementBody(context)),
                          if (at > 0)
                            ManagementMiddleText(
                              file.path.substring(0, at),
                              style: muted,
                            ),
                          Wrap(
                            spacing: 8,
                            children: [
                              if (file.changed)
                                ManagementLineCounts(
                                  files: [
                                    ManagementFileChange(
                                      file.path,
                                      file.added,
                                      file.removed,
                                    ),
                                  ],
                                ),
                              if (file.size > 0)
                                Text(
                                  managementFileSize(file.size),
                                  style: muted,
                                ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    if (file.diff)
                      Icon(
                        open ? Icons.expand_more : Icons.chevron_right,
                        size: 16,
                        color: colors.onSurfaceVariant,
                      ),
                  ],
                ),
              ),
            ),
          ),
          if (file.problem case final problem?)
            ManagementText(
              managementRemoteResultCode(problem).text,
              values: {'name': computer},
              style: theme.textTheme.bodySmall?.copyWith(
                color: ManagementColors.waiting,
              ),
            )
          else
            _copy(context),
          if (open) ...[
            if (controller.diffFailures[file.id] case final error?)
              _failure(
                context,
                managementRemoteResultError(error),
                () => unawaited(controller.loadDiff(file)),
              )
            else if (detail == null)
              ManagementText('Loading details…', style: muted)
            else ...[
              for (final diff in detail.diffs) ManagementDiffCard(diff: diff),
              if (detail.truncated)
                ManagementText('The rest is too long to show.', style: muted),
            ],
          ],
        ],
      ),
    );
  }

  Widget _button(
    BuildContext context,
    String label,
    IconData icon,
    VoidCallback? action,
  ) => TextButton.icon(
    style: TextButton.styleFrom(
      visualDensity: touch ? VisualDensity.standard : VisualDensity.compact,
      padding: const EdgeInsets.symmetric(horizontal: 8),
      minimumSize: Size(touch ? 44 : 0, touch ? 44 : 26),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: Theme.of(context).textTheme.labelMedium,
    ),
    onPressed: action,
    icon: Icon(icon, size: 14),
    label: ManagementText(label),
  );

  Widget _failure(
    BuildContext context,
    ManagementRemoteResultWords words,
    VoidCallback retry,
  ) => Wrap(
    crossAxisAlignment: WrapCrossAlignment.center,
    spacing: 8,
    children: [
      ManagementText(
        words.text,
        values: {'name': computer},
        style: Theme.of(context).textTheme.bodySmall
            ?.copyWith(color: Theme.of(context).colorScheme.error),
      ),
      switch (words.step) {
        ManagementRemoteResultStep.retry => _button(
          context,
          'Retry',
          Icons.refresh,
          retry,
        ),
        ManagementRemoteResultStep.refresh => _button(
          context,
          'Refresh',
          Icons.refresh,
          () => unawaited(controller.load()),
        ),
        ManagementRemoteResultStep.none => const SizedBox.shrink(),
      },
    ],
  );

  Widget _copy(BuildContext context) {
    final copy = controller.copyOf(file);
    void fetch() => unawaited(controller.fetch(file));
    if (controller.reading[file.id] case final read?) {
      return _progress(context, read);
    }
    if (controller.failures[file.id] case final error?) {
      return _failure(
        context,
        managementRemoteResultError(error),
        copy.state == ManagementRemoteCopyState.ready
            ? () => unawaited(_preview(context))
            : fetch,
      );
    }
    return switch (copy.state) {
      ManagementRemoteCopyState.none => Align(
        alignment: AlignmentDirectional.centerStart,
        child: _button(context, 'Get File', Icons.download, fetch),
      ),
      ManagementRemoteCopyState.fetching => _progress(
        context,
        copy.size > 0 ? copy.received / copy.size : null,
      ),
      ManagementRemoteCopyState.failed => _failure(
        context,
        managementRemoteCopyProblem(copy.problem ?? 'unavailable'),
        fetch,
      ),
      ManagementRemoteCopyState.ready => _ready(context, copy),
    };
  }

  Widget _progress(BuildContext context, double? value) => Column(
    crossAxisAlignment: CrossAxisAlignment.start,
    spacing: 4,
    children: [
      ManagementText(
        'Getting File ({percent}%)',
        values: {'percent': ((value ?? 0) * 100).round()},
        style: Theme.of(context).textTheme.bodySmall,
      ),
      LinearProgressIndicator(value: value, minHeight: 3),
    ],
  );

  /// What can run is only ever shown in its folder.
  Widget _ready(BuildContext context, ManagementRemoteCopy copy) {
    final access = ManagementFileScope.of(context);
    final path = access != null && access.local ? copy.path : null;
    final runs = file.runnable || copy.runnable;
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant);
    final reveal = access?.platform().revealFile;
    return Wrap(
      crossAxisAlignment: WrapCrossAlignment.center,
      spacing: 8,
      children: [
        ManagementText('Received', style: muted),
        if (path != null) ...[
          if (!runs)
            _button(
              context,
              'Open',
              Icons.open_in_new,
              () => unawaited(_open(context, access!, path)),
            ),
          if (reveal != null)
            _button(
              context,
              'Show in Folder',
              Icons.folder_open,
              () => unawaited(reveal(path)),
            )
          else if (runs)
            SelectableText(path, style: muted),
        ] else if (runs)
          ManagementText(
            'This file can run as a program, so it is not opened here. It can be found on the computer of this chat.',
            style: muted,
          )
        else if (access != null)
          _button(
            context,
            'Preview',
            Icons.visibility_outlined,
            () => unawaited(_preview(context)),
          ),
      ],
    );
  }

  Future<void> _open(
    BuildContext context,
    ManagementFileAccess access,
    String path,
  ) => openManagementFile(context, access, ManagementAttachment.file(path));

  Future<void> _preview(BuildContext context) async {
    final access = ManagementFileScope.of(context, listen: false);
    final content = await controller.read(file);
    if (content == null || access == null || !context.mounted) return;
    await openManagementFile(
      context,
      access,
      ManagementAttachment.upload(file.name, content),
    );
  }
}
