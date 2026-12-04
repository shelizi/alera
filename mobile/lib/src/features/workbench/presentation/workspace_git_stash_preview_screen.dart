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
  });

  final String workspaceId;
  final MobileGitStashItem item;
  final Future<MobileGitStashPreview> Function() load;

  @override
  State<WorkspaceGitStashPreviewScreen> createState() =>
      _WorkspaceGitStashPreviewScreenState();
}

class _WorkspaceGitStashPreviewScreenState
    extends State<WorkspaceGitStashPreviewScreen> {
  late Future<MobileGitStashPreview> _preview;
  bool _staged = true;

  @override
  void initState() {
    super.initState();
    _preview = widget.load();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text('Stash ${widget.item.oid.substring(0, 8)}')),
    body: SafeArea(
      child: FutureBuilder<MobileGitStashPreview>(
        future: _preview,
        builder: (context, snapshot) {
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
                  const Text('Could not load stash diff.'),
                  TextButton(
                    onPressed: () {
                      final next = widget.load();
                      setState(() {
                        _preview = next;
                      });
                    },
                    child: const Text('Retry'),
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
                    Text(
                      widget.item.message,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    const SizedBox(height: AleraTokens.space12),
                    SegmentedButton<bool>(
                      segments: const [
                        ButtonSegment(value: true, label: Text('Staged')),
                        ButtonSegment(value: false, label: Text('Unstaged')),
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
                  emptyMessage: _staged
                      ? 'No staged changes in this stash.'
                      : 'No unstaged changes in this stash.',
                ),
              ),
            ],
          );
        },
      ),
    ),
  );
}
