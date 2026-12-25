import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_localizations.dart';

typedef ManagementToolDetailLoader = Future<ManagementToolDetail?> Function();

/// Input, output and changed files of an opened tool call. They are loaded
/// when the call is opened, and again whenever a running call reports news.
class ManagementToolDetailView extends StatefulWidget {
  const ManagementToolDetailView({
    super.key,
    required this.load,
    required this.updates,
    required this.fallback,
    this.initial,
    this.path,
  });
  final ManagementToolDetailLoader load;
  final int updates;

  /// Known from an earlier visit, so scrolling back moves nothing.
  final ManagementToolDetail? initial;

  /// Shows only what the call did to this file.
  final String? path;

  /// Shown when nothing was saved about the call.
  final Widget fallback;

  @override
  State<ManagementToolDetailView> createState() =>
      _ManagementToolDetailViewState();
}

class _ManagementToolDetailViewState extends State<ManagementToolDetailView> {
  late ManagementToolDetail? _detail = widget.initial;
  bool _loading = false;
  bool _again = false;
  bool _settled = false;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void didUpdateWidget(covariant ManagementToolDetailView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.updates != widget.updates) unawaited(_load());
  }

  Future<void> _load() async {
    if (_loading) {
      _again = true;
      return;
    }
    _loading = true;
    try {
      final detail = await widget.load();
      if (mounted) setState(() => _detail = detail ?? _detail);
    } catch (_) {
      // An older Host or a lost connection. The summary is still there.
    } finally {
      _loading = false;
      if (mounted) {
        setState(() => _settled = true);
        if (_again) {
          _again = false;
          unawaited(_load());
        }
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final detail = _detail;
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant);
    if (detail == null) {
      return _settled
          ? widget.fallback
          : ManagementText('Loading details…', style: muted);
    }
    if (widget.path case final path?) {
      final diffs = [
        for (final diff in detail.diffs)
          if (diff.file.path == path) ManagementDiffCard(diff: diff),
      ];
      return diffs.isEmpty ? widget.fallback : Column(children: diffs);
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (detail.input case final input?)
          _TextBlock(label: 'Input', text: input),
        for (final diff in detail.diffs) ManagementDiffCard(diff: diff),
        if (detail.output case final output?)
          _TextBlock(label: 'Output', text: output),
        if (detail.truncated)
          ManagementText(
            'Part of this was too long and is not kept.',
            style: muted,
          ),
      ],
    );
  }
}

TextStyle? _mono(BuildContext context) =>
    Theme.of(context).textTheme.bodySmall
        ?.copyWith(fontFamily: 'JetBrains Mono', height: 1.45);

class _Frame extends StatelessWidget {
  const _Frame({
    required this.header,
    required this.copied,
    required this.child,
  });
  final Widget header;
  final String copied;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Container(
      clipBehavior: Clip.antiAlias,
      margin: const EdgeInsets.only(bottom: 6),
      decoration: BoxDecoration(
        color: colors.surfaceContainerLowest,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: colors.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(left: 10),
            child: Row(
              children: [
                Expanded(child: header),
                IconButton(
                  tooltip: managementText(context, 'Copy'),
                  iconSize: 14,
                  visualDensity: VisualDensity.compact,
                  onPressed: () =>
                      unawaited(Clipboard.setData(ClipboardData(text: copied))),
                  icon: const Icon(Icons.copy_outlined),
                ),
              ],
            ),
          ),
          if (copied.isNotEmpty) ...[
            const Divider(height: 1),
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 320),
              child: SingleChildScrollView(
                primary: false,
                padding: const EdgeInsets.all(10),
                child: child,
              ),
            ),
          ],
        ],
      ),
    );
  }
}

class _TextBlock extends StatelessWidget {
  const _TextBlock({required this.label, required this.text});
  final String label;
  final String text;

  @override
  Widget build(BuildContext context) => _Frame(
    header: ManagementText(
      label,
      style: Theme.of(context).textTheme.labelSmall,
    ),
    copied: text,
    child: SelectableText(text, style: _mono(context)),
  );
}

/// "+12 −3" in the usual colors.
class ManagementLineCounts extends StatelessWidget {
  const ManagementLineCounts({super.key, required this.files});
  final List<ManagementFileChange> files;

  static const added = Color(0xFF3FB950);
  static const removed = Color(0xFFF85149);

  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.labelSmall;
    var plus = 0;
    var minus = 0;
    for (final file in files) {
      plus += file.added;
      minus += file.removed;
    }
    return Text.rich(
      TextSpan(
        children: [
          TextSpan(
            text: '+$plus',
            style: const TextStyle(color: added),
          ),
          TextSpan(
            text: ' −$minus',
            style: const TextStyle(color: removed),
          ),
        ],
      ),
      style: style,
    );
  }
}

class ManagementDiffCard extends StatelessWidget {
  const ManagementDiffCard({super.key, required this.diff});
  final ({ManagementFileChange file, String patch}) diff;

  @override
  Widget build(BuildContext context) {
    final muted = Theme.of(context).colorScheme.onSurfaceVariant;
    final path = diff.file.path;
    final name = path.split(RegExp(r'[\\/]')).last;
    return _Frame(
      header: Tooltip(
        message: path,
        child: Row(
          children: [
            Flexible(
              child: Text(
                name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Theme.of(context).textTheme.labelMedium,
              ),
            ),
            const SizedBox(width: 8),
            ManagementLineCounts(files: [diff.file]),
          ],
        ),
      ),
      copied: diff.patch,
      // One text for the whole patch: thousands of lines stay one widget.
      child: SelectableText.rich(
        TextSpan(
          children: [
            for (final line in diff.patch.trimRight().split('\n'))
              TextSpan(
                text: '$line\n',
                style: line.startsWith('+')
                    ? TextStyle(
                        color: ManagementLineCounts.added,
                        backgroundColor: ManagementLineCounts.added.withValues(
                          alpha: 0.1,
                        ),
                      )
                    : line.startsWith('-')
                    ? TextStyle(
                        color: ManagementLineCounts.removed,
                        backgroundColor: ManagementLineCounts.removed
                            .withValues(alpha: 0.1),
                      )
                    : line.startsWith('@@')
                    ? TextStyle(color: muted)
                    : null,
              ),
          ],
        ),
        style: _mono(context),
      ),
    );
  }
}
