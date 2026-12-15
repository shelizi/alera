import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';

class WorkspaceGitStashPreviewScreen extends StatefulWidget {
  const WorkspaceGitStashPreviewScreen({
    super.key,
    required this.workspaceId,
    required this.item,
    required this.load,
    this.isCurrent,
    this.scopeLabel,
  });

  final String workspaceId;
  final MobileGitStashItem item;
  final Future<MobileGitStashPreview> Function() load;
  final bool Function()? isCurrent;
  final String? scopeLabel;

  @override
  State<WorkspaceGitStashPreviewScreen> createState() =>
      _WorkspaceGitStashPreviewScreenState();
}

class _WorkspaceGitStashPreviewScreenState
    extends State<WorkspaceGitStashPreviewScreen> {
  late Future<MobileGitStashPreview> _preview;
  bool _staged = true;
  Timer? _guard;
  bool _retired = false;
  bool get _current => !_retired && (widget.isCurrent?.call() ?? true);

  @override
  void initState() {
    super.initState();
    _preview = widget.load();
    if (widget.isCurrent != null) {
      _guard = Timer.periodic(const Duration(milliseconds: 400), (_) {
        if (!mounted || _retired || _current) return;
        setState(() => _retired = true);
        _guard?.cancel();
      });
    }
  }

  @override
  void dispose() {
    _guard?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: MobileText(
        'Stash {sha}',
        values: {'sha': widget.item.oid.substring(0, 8)},
      ),
    ),
    body: SafeArea(
      child: FutureBuilder<MobileGitStashPreview>(
        future: _preview,
        builder: (context, snapshot) {
          if (!_current) {
            return const Center(
              child: MobileText(
                'Repository scope changed. Return to Source Control.',
              ),
            );
          }
          if (snapshot.connectionState != ConnectionState.done) {
            return const Center(child: CircularProgressIndicator());
          }
          final preview = snapshot.data;
          if (snapshot.hasError ||
              preview == null ||
              preview.workspaceId != widget.workspaceId ||
              preview.oid != widget.item.oid) {
            return Center(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const MobileText('Could not load stash diff.'),
                  TextButton(
                    onPressed: () {
                      final next = widget.load();
                      setState(() {
                        _preview = next;
                      });
                    },
                    child: const MobileText('Retry'),
                  ),
                ],
              ),
            );
          }
          return Column(
            children: [
              Padding(
                padding: AleraTokens.contentPadding,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (widget.scopeLabel != null)
                      Text(
                        widget.scopeLabel!,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    Text(
                      widget.item.message,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    const SizedBox(height: AleraTokens.space12),
                    SegmentedButton<bool>(
                      segments: const [
                        ButtonSegment(value: true, label: MobileText('Staged')),
                        ButtonSegment(
                          value: false,
                          label: MobileText('Unstaged'),
                        ),
                      ],
                      selected: {_staged},
                      onSelectionChanged: (value) =>
                          setState(() => _staged = value.single),
                    ),
                  ],
                ),
              ),
              Expanded(
                child: MobileGitPatchView(
                  key: ValueKey(_staged),
                  patch: _staged ? preview.stagedPatch : preview.unstagedPatch,
                  truncated: _staged
                      ? preview.stagedTruncated
                      : preview.unstagedTruncated,
                  emptyMessage: mobileText(
                    context,
                    _staged
                        ? 'No staged changes in this stash.'
                        : 'No unstaged changes in this stash.',
                  ),
                ),
              ),
            ],
          );
        },
      ),
    ),
  );
}
