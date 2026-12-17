import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_text_field.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

class const WorkspaceGitCommitScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceGitCommitScreen> createState() =>
      _WorkspaceGitCommitScreenState();
}

class _WorkspaceGitCommitScreenState
    extends ConsumerState<WorkspaceGitCommitScreen> {
  static final _logger = Logger('WorkspaceGitCommitScreen');
  final _message = TextEditingController();
  MobileGitCommitPreview? _preview;
  String? _error;
  bool _busy = true;
  bool _awaitingConfirmation = false;

  @override
  void initState() {
    super.initState();
    unawaited(_reload());
  }

  @override
  void dispose() {
    _message.dispose();
    super.dispose();
  }

  Future<MobileWorkspaceGitCommitClient> _client() async {
    final client = await ref.read(
      workspaceClientProvider(widget.hostId).future,
    );
    if (client is! MobileWorkspaceGitCommitClient ||
        !(client as MobileWorkspaceGitCommitClient)
            .supportsWorkspaceGitCommit) {
      throw UnsupportedError('Update the paired Host to commit.');
    }
    return client as MobileWorkspaceGitCommitClient;
  }

  Future<void> _reload() async {
    setState(() {
      _busy = true;
      _preview = null;
      _error = null;
    });
    try {
      final preview = await (await _client()).loadWorkspaceGitCommitPreview(
        widget.workspaceId,
      );
      if (mounted) setState(() => _preview = preview);
    } on Object catch (error, trace) {
      _logger.warning(
        'Staged review failed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(
          () => _error = 'Cannot review staged changes. Refresh after checking the Host Git state.',
        );
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _openPatch(MobileGitCommitPreview preview, String path) async {
    if (_busy) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => _StagedPatchScreen(
          hostId: widget.hostId,
          preview: preview,
          path: path,
        ),
      ),
    );
  }

  Future<void> _generate() async {
    final preview = _preview;
    if (_busy || preview == null || preview.stagedFiles == 0) return;
    setState(() {
      _busy = true;
      _awaitingConfirmation = _message.text.trim().isNotEmpty;
    });
    try {
      if (_awaitingConfirmation) {
        final approved = await showDialog<bool>(
          context: context,
          builder: (context) => AleraConfirmDialog(
            cancelLabel: mobileText(context, 'Cancel'),
            title: mobileText(context, 'Replace commit message?'),
            message: mobileText(
              context,
              'Generate a new message using the reviewed staged changes and the Host AI Assist settings?',
            ),
            confirmLabel: mobileText(context, 'Generate'),
          ),
        );
        if (!mounted || approved != true) return;
        setState(() => _awaitingConfirmation = false);
      }
      final generated = await (await _client())
          .generateWorkspaceGitCommitMessage(preview);
      if (!mounted) return;
      setState(() {
        _message.text = generated;
        _error = null;
      });
    } on Object catch (error, trace) {
      _logger.warning(
        'AI Commit generation failed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(() {
          _preview = null;
          _error = 'AI message not confirmed. Check AI Assist settings and refresh staged changes; your draft is retained.';
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _awaitingConfirmation = false;
        });
      }
    }
  }

  Future<void> _commit() async {
    final preview = _preview;
    final message = _message.text.trim();
    if (_busy ||
        preview == null ||
        preview.stagedFiles == 0 ||
        message.isEmpty ||
        utf8.encode(message).length > 65536) {
      return;
    }
    setState(() {
      _busy = true;
      _awaitingConfirmation = true;
    });
    try {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AleraConfirmDialog(
          cancelLabel: mobileText(context, 'Cancel'),
          title: mobileText(context, 'Commit reviewed staged changes?'),
          message: mobileText(
            context,
            'Commit {count} staged files to {branch}? Unstaged and untracked files will not be included. Nothing will be pushed.',
            {'count': preview.stagedFiles, 'branch': preview.branch},
          ),
          confirmLabel: mobileText(context, 'Commit'),
        ),
      );
      if (!mounted || confirmed != true) return;
      setState(() => _awaitingConfirmation = false);
      final oid = await (await _client()).commitWorkspaceGitStaged(
        preview,
        message,
      );
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            mobileText(context, 'Committed {id}', {'id': oid.substring(0, 8)}),
          ),
        ),
      );
      Navigator.of(context).pop();
    } on Object catch (error, trace) {
      _logger.warning(
        'Commit not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        setState(() {
          _preview = null;
          _error = 'Commit not confirmed. Check Git history and refresh before retrying; your message is retained.';
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _awaitingConfirmation = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final preview = _preview;
    final ready = !_busy && preview != null && preview.stagedFiles > 0;
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Commit Staged'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh staged review'),
            onPressed: _busy ? null : _reload,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            if (_busy && !_awaitingConfirmation)
              const LinearProgressIndicator(),
            Expanded(
              child: ListView(
                padding: AleraTokens.contentPadding,
                children: [
                  if (_error != null)
                    Text(
                      mobileText(context, _error!),
                      style: TextStyle(
                        color: Theme.of(context).colorScheme.error,
                      ),
                    ),
                  if (preview != null) ...[
                    Text(
                      mobileText(context, '{branch} · {count} staged files', {
                        'branch': preview.branch,
                        'count': preview.stagedFiles,
                      }),
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    Text(
                      mobileText(context, 'HEAD {head} · Index {index}', {
                        'head': preview.headOid.substring(0, 8),
                        'index': preview.indexTreeOid.substring(0, 8),
                      }),
                    ),
                    if (preview.hasMorePaths)
                      Text(
                        mobileText(
                          context,
                          'Showing {count} paths; the entire staged tree is included.',
                          {'count': preview.paths.length},
                        ),
                      ),
                    if (preview.stagedFiles == 0)
                      const MobileText('No staged changes.'),
                  ],
                  const SizedBox(height: AleraTokens.space12),
                  AleraTextField(
                    controller: _message,
                    labelText: mobileText(context, 'Commit message'),
                    minLines: 3,
                    maxLines: 8,
                    enabled: !_busy,
                    onChanged: (_) => setState(() {}),
                  ),
                  const SizedBox(height: AleraTokens.space8),
                  OutlinedButton.icon(
                    onPressed: ready ? _generate : null,
                    icon: const Icon(Icons.auto_awesome_outlined),
                    label: const MobileText('Generate AI message'),
                  ),
                  FilledButton(
                    onPressed:
                        ready &&
                            _message.text.trim().isNotEmpty &&
                            utf8.encode(_message.text).length <= 65536
                        ? _commit
                        : null,
                    child: const MobileText('Commit Staged'),
                  ),
                  const SizedBox(height: AleraTokens.space12),
                  if (preview != null) ...[
                    Text(
                      mobileText(context, 'Staged files · tap to review'),
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    for (final path in preview.paths)
                      ListTile(
                        dense: true,
                        title: Text(
                          path,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        leading: const Icon(Icons.description_outlined),
                        trailing: const Icon(Icons.chevron_right),
                        onTap: _busy ? null : () => _openPatch(preview, path),
                      ),
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const _StagedPatchScreen({
  required final String hostId,
  required final MobileGitCommitPreview preview,
  required final String path,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_StagedPatchScreen> createState() => _StagedPatchScreenState();
}

class _StagedPatchScreenState extends ConsumerState<_StagedPatchScreen> {
  late final Future<MobileGitStagedPatch> _patch;

  @override
  void initState() {
    super.initState();
    _patch = _load();
  }

  Future<MobileGitStagedPatch> _load() async {
    final client = await ref.read(
      workspaceClientProvider(widget.hostId).future,
    );
    if (client is! MobileWorkspaceGitCommitClient) {
      throw StateError('Staged review unavailable.');
    }
    return (client as MobileWorkspaceGitCommitClient)
        .loadWorkspaceGitStagedPatch(widget.preview, widget.path);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(widget.path, overflow: TextOverflow.ellipsis)),
    body: SafeArea(
      child: FutureBuilder<MobileGitStagedPatch>(
        future: _patch,
        builder: (context, snapshot) {
          if (snapshot.hasError) {
            return const Center(
              child: MobileText(
                'Staged review changed or is unavailable. Return and refresh.',
              ),
            );
          }
          final patch = snapshot.data;
          if (patch == null) {
            return const Center(child: CircularProgressIndicator());
          }
          return MobileGitPatchView(
            patch: patch.patch,
            truncated: patch.truncated,
          );
        },
      ),
    ),
  );
}
