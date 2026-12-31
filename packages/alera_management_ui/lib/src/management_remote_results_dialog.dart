import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_file_access.dart';
import 'management_localizations.dart';
import 'management_remote_result_row.dart';
import 'management_remote_result_words.dart';
import 'management_remote_results_controller.dart';
import 'management_transcript_line.dart' show ManagementSpinner;

/// Among the buttons of a card of work on another computer, in the look of
/// "View Changes" for work of this one.
class ManagementRemoteResultsButton extends StatelessWidget {
  const ManagementRemoteResultsButton({
    super.key,
    required this.touch,
    required this.onPressed,
  });
  final bool touch;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) => OutlinedButton.icon(
    style: OutlinedButton.styleFrom(
      visualDensity: touch ? VisualDensity.standard : VisualDensity.compact,
      padding: const EdgeInsets.symmetric(horizontal: 8),
      minimumSize: Size(0, touch ? 44 : 26),
      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      textStyle: Theme.of(context).textTheme.labelMedium,
    ),
    onPressed: onPressed,
    icon: const Icon(Icons.difference_outlined, size: 14),
    label: const ManagementText('Files Changed'),
  );
}

Future<void> showManagementRemoteResults(
  BuildContext context, {
  required ManagementAgentClient client,
  required ManagementAssignment work,
  required bool touch,
}) {
  final locale = managementLocale(context);
  final theme = Theme.of(context);
  final files = ManagementFileScope.of(context, listen: false);
  return showDialog<void>(
    context: context,
    builder: (context) {
      final size = MediaQuery.sizeOf(context);
      final view = ManagementRemoteResultsView(
        client: client,
        work: work,
        touch: touch,
      );
      final child = files == null
          ? view
          // A file in a tab lies below the dialog, which is in the way then.
          : ManagementFileScope(
              access: files,
              onShown: () => Navigator.of(context).pop(),
              child: view,
            );
      return ManagementLocaleScope(
        locale: locale,
        child: Theme(
          data: theme,
          child: size.width < 600
              ? Dialog.fullscreen(child: SafeArea(child: child))
              : Dialog(
                  clipBehavior: Clip.antiAlias,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(
                      maxWidth: 720,
                      maxHeight: size.height * 0.8,
                    ),
                    child: child,
                  ),
                ),
        ),
      );
    },
  );
}

class ManagementRemoteResultsView extends StatefulWidget {
  const ManagementRemoteResultsView({
    super.key,
    required this.client,
    required this.work,
    required this.touch,
  });
  final ManagementAgentClient client;
  final ManagementAssignment work;
  final bool touch;

  @override
  State<ManagementRemoteResultsView> createState() =>
      _ManagementRemoteResultsViewState();
}

class _ManagementRemoteResultsViewState
    extends State<ManagementRemoteResultsView> {
  late final _controller = ManagementRemoteResultsController(
    client: widget.client,
    assignmentId: widget.work.id,
  );

  @override
  void initState() {
    super.initState();
    unawaited(_controller.load());
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  String get _computer => widget.work.remote?.hostName ?? '';

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _controller,
    builder: (context, _) {
      final theme = Theme.of(context);
      return Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 4, 4),
            child: Row(
              children: [
                Expanded(
                  child: ManagementText(
                    'Files Changed',
                    style: theme.textTheme.titleSmall,
                  ),
                ),
                IconButton(
                  key: const Key('management-remote-results-refresh'),
                  tooltip: managementText(context, 'Refresh'),
                  onPressed: _controller.loading
                      ? null
                      : () => unawaited(_controller.load()),
                  icon: const Icon(Icons.refresh, size: 18),
                ),
                IconButton(
                  tooltip: managementText(context, 'Close'),
                  onPressed: () => Navigator.of(context).pop(),
                  icon: const Icon(Icons.close, size: 18),
                ),
              ],
            ),
          ),
          const Divider(height: 1),
          Flexible(child: _body(context)),
        ],
      );
    },
  );

  Widget _body(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    Widget padded(List<Widget> children) => Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 8,
        children: children,
      ),
    );
    if (_controller.loading) {
      return padded([
        const ManagementSpinner.indeterminate(),
        ManagementText('Asking the Other Computer…', style: muted),
      ]);
    }
    if (_controller.failed case final error?) {
      return padded([
        ManagementText(
          managementRemoteResultError(error).text,
          values: {'name': _computer},
        ),
        OutlinedButton(
          style: OutlinedButton.styleFrom(
            minimumSize: Size(0, widget.touch ? 44 : 32),
          ),
          onPressed: () => unawaited(_controller.load()),
          child: const ManagementText('Try Again'),
        ),
      ]);
    }
    final results = _controller.results;
    if (results == null) return const SizedBox.shrink();
    return ListView(
      shrinkWrap: true,
      padding: const EdgeInsets.all(16),
      children: [
        if (results.shared)
          ManagementText(
            'This may include changes of other Agents or of the user.',
            style: muted,
          ),
        if (results.files.isEmpty)
          const ManagementText('There are no files to show for this work yet.'),
        for (final file in results.files)
          ManagementRemoteResultRow(
            file: file,
            controller: _controller,
            computer: _computer,
            touch: widget.touch,
          ),
        if (results.more > 0)
          ManagementText(
            '{count} more files are not listed.',
            values: {'count': results.more},
            style: muted,
          ),
      ],
    );
  }
}
