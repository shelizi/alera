import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Adds a folder of the Host, or clones a repository into one. Pops the id of
/// the project's main workspace.
class const AddProjectDialog({
  super.key,
  required final MobileRuntimeClient client,
}) extends StatefulWidget {
  @override
  State<AddProjectDialog> createState() => _AddProjectDialogState();
}

class _AddProjectDialogState extends State<AddProjectDialog> {
  static const _listHeight = 260.0;
  static const _pollEvery = Duration(seconds: 1);

  final _url = TextEditingController();
  List<HostDirectoryRoot> _roots = const [];
  HostDirectoryListing? _folder;
  bool _clone = false;
  bool _busy = true;
  ProjectCloneJob? _job;
  Object? _error;

  @override
  void initState() {
    super.initState();
    unawaited(
      _run(() async => _roots = await widget.client.hostDirectoryRoots()),
    );
  }

  @override
  void dispose() {
    _url.dispose();
    super.dispose();
  }

  Future<void> _run(Future<void> Function() action) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } on Object catch (error) {
      _error = error;
    }
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _open(String path) =>
      _run(() async => _folder = await widget.client.listHostDirectory(path));

  void _up() {
    final parent = _folder?.parentPath;
    parent == null ? setState(() => _folder = null) : unawaited(_open(parent));
  }

  Future<void> _add() => _run(() async {
    final folder = _folder!;
    if (!_clone) {
      final result = await widget.client.registerProject(path: folder.path);
      if (mounted) Navigator.of(context).pop(result.mainWorkspace.id);
      return;
    }
    final url = _url.text.trim();
    var job = await widget.client.startProjectClone(
      url: url,
      parentPath: folder.path,
      directoryName: repositoryFolderName(url)!,
    );
    while (mounted && job.isActive) {
      setState(() => _job = job);
      await Future<void>.delayed(_pollEvery);
      if (!mounted) return;
      final jobs = await widget.client.listProjectCloneJobs();
      job = jobs.firstWhere(
        (other) => other.id == job.id,
        orElse: () => throw StateError('The Host no longer reports the clone.'),
      );
    }
    if (!mounted) return;
    setState(() => _job = null);
    if (job.status != .completed || job.workspaceId == null) {
      throw StateError(job.error ?? 'The repository could not be cloned.');
    }
    Navigator.of(context).pop(job.workspaceId);
  });

  @override
  Widget build(BuildContext context) {
    final folder = _folder;
    final job = _job;
    final ready =
        !_busy &&
        folder != null &&
        (!_clone || repositoryFolderName(_url.text.trim()) != null);
    return AlertDialog(
      title: const Tr('Add Project'),
      content: SizedBox(
        width: AleraWebTokens.dialogWidth,
        child: Column(
          mainAxisSize: .min,
          crossAxisAlignment: .stretch,
          spacing: AleraTokens.space12,
          children: [
            Wrap(
              spacing: AleraTokens.space8,
              children: [
                for (final (label, clone) in [
                  ('Folder on the Host', false),
                  ('Clone a Repository', true),
                ])
                  ChoiceChip(
                    label: Tr(label),
                    showCheckmark: false,
                    selected: _clone == clone,
                    onSelected: _busy
                        ? null
                        : (_) => setState(() => _clone = clone),
                  ),
              ],
            ),
            if (_clone)
              TextField(
                controller: _url,
                enabled: !_busy,
                decoration: InputDecoration(
                  labelText: context.tr('Repository URL'),
                  hintText: 'https://github.com/owner/name.git',
                ),
                onChanged: (_) => setState(() {}),
              ),
            Row(
              spacing: AleraTokens.space8,
              children: [
                IconButton(
                  tooltip: context.tr('Parent Folder'),
                  onPressed: _busy || folder == null ? null : _up,
                  icon: const Icon(
                    LucideIcons.arrowUp,
                    size: AleraTokens.space16,
                  ),
                ),
                Expanded(
                  child: Text(
                    folder?.path ??
                        (_clone
                            ? context.tr('Choose where to put it')
                            : context.tr('Choose a folder')),
                    overflow: .ellipsis,
                  ),
                ),
              ],
            ),
            SizedBox(
              height: _listHeight,
              child: ListView(
                children: [
                  for (final (name, path) in [
                    if (folder == null)
                      for (final root in _roots) (root.name, root.path)
                    else
                      for (final entry in folder.entries)
                        (entry.name, entry.path),
                  ])
                    ListTile(
                      key: ValueKey(path),
                      leading: const Icon(
                        LucideIcons.folder,
                        size: AleraTokens.space16,
                      ),
                      title: Text(name, overflow: .ellipsis),
                      onTap: _busy ? null : () => unawaited(_open(path)),
                    ),
                ],
              ),
            ),
            if (_busy)
              LinearProgressIndicator(
                value: switch (job?.progressPercent) {
                  final percent? => percent / 100,
                  null => null,
                },
              ),
            if (job != null) Text(job.message ?? job.phase),
            if (_error case final error?)
              Tr(
                errorText(error),
                style: const TextStyle(color: AleraTokens.error),
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () {
            if (job != null) {
              widget.client.cancelProjectClone(job.id).ignore();
            }
            Navigator.of(context).pop();
          },
          child: const Tr('Cancel'),
        ),
        FilledButton(
          onPressed: ready ? () => unawaited(_add()) : null,
          child: Text(
            _clone ? context.tr('Clone Here') : context.tr('Add This Folder'),
          ),
        ),
      ],
    );
  }
}

/// The folder Git would clone [url] into, or null when it names none.
String? repositoryFolderName(String url) {
  final last = url
      .replaceFirst(RegExp(r'/+$'), '')
      .split(RegExp('[/:]'))
      .last
      .replaceFirst(RegExp(r'\.git$'), '');
  return url.contains(RegExp('[/:]')) &&
          last.isNotEmpty &&
          isSafeMobileWorkspaceFileName(last)
      ? last
      : null;
}
