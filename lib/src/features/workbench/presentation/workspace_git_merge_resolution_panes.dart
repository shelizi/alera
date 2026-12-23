part of 'workspace_git_merge_resolution_dialog.dart';

extension _MergeResolutionDialogPanes on _MergeResolutionDialogState {
  Widget _buildDetailPane(BuildContext context, {required bool aiEnabled}) {
    if (_files.isEmpty) {
      if (_mergeInProgress) {
        return _MergeCompletePane(
          controller: _commitMessageController,
          busy: _busy,
          onComplete: _completeMerge,
        );
      }
      return Center(
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            const Icon(
              AleraIcons.check,
              size: AleraTokens.space32,
              color: AleraTokens.success,
            ),
            const SizedBox(height: AleraTokens.space8),
            Text(
              context.tr('No merge conflicts remain.'),
              style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                color: AleraTokens.foregroundMuted,
              ),
            ),
          ],
        ),
      );
    }

    final file = _selectedFile;
    final data = _preview;
    if (file == null || data == null) {
      return Center(
        child: Text(
          context.tr('No unresolved conflicts'),
          style: Theme.of(context).textTheme.bodyMedium?.copyWith(
            color: AleraTokens.foregroundMuted,
          ),
        ),
      );
    }

    final doc = _document;
    final hasParsedHunks =
        doc != null && doc.hasHunks && !doc.hasUnparseableMarkers;
    final hasTextStages = !data.isBinary && !data.isSpecial;
    final hasSuggestion = _suggestion != null && _suggestedFile == file;

    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        _buildFileToolbar(
          context,
          file: file,
          preview: data,
          hasParsedHunks: hasParsedHunks,
          hasTextStages: hasTextStages,
          aiEnabled: aiEnabled,
        ),
        if (_generating)
          Container(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space16,
              vertical: AleraTokens.space8,
            ),
            color: AleraTokens.surfaceVariant,
            child: Row(
              children: <Widget>[
                const SizedBox(
                  width: AleraTokens.iconMd,
                  height: AleraTokens.iconMd,
                  child: CircularProgressIndicator(
                    strokeWidth: AleraTokens.strokeSm,
                  ),
                ),
                const SizedBox(width: AleraTokens.space8),
                Expanded(
                  child: Text(
                    context.tr('Generating AI merge suggestion...'),
                    style: Theme.of(context).textTheme.bodySmall?.copyWith(
                      color: AleraTokens.foregroundMuted,
                    ),
                  ),
                ),
                TextButton(
                  onPressed: _cancelSuggestion,
                  child: Text(context.tr('Cancel')),
                ),
              ],
            ),
          ),
        if (hasSuggestion)
          Container(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space16,
              vertical: AleraTokens.space8,
            ),
            decoration: const BoxDecoration(
              color: AleraTokens.surfaceVariant,
              border: Border(
                bottom: BorderSide(color: AleraTokens.borderSubtle),
              ),
            ),
            child: Row(
              children: <Widget>[
                const Icon(
                  AleraIcons.ai,
                  size: AleraTokens.iconLg,
                  color: AleraTokens.info,
                ),
                const SizedBox(width: AleraTokens.space8),
                Expanded(
                  child: Text(
                    context.tr('AI suggestion ready for review.'),
                    style: Theme.of(context).textTheme.bodySmall?.copyWith(
                      color: AleraTokens.foreground,
                    ),
                  ),
                ),
                TextButton(
                  onPressed: _reviewSuggestion,
                  child: Text(context.tr('Review AI Suggestion')),
                ),
                const SizedBox(width: AleraTokens.space4),
                FilledButton.tonal(
                  onPressed: _applySuggestionToEditor,
                  child: Text(context.tr('Apply to Editor')),
                ),
              ],
            ),
          ),
        const Divider(
          height: AleraTokens.dividerExtent,
          color: AleraTokens.borderSubtle,
        ),
        Expanded(
          child: _buildFileBody(
            context,
            preview: data,
            document: doc,
            hasParsedHunks: hasParsedHunks,
          ),
        ),
        const Divider(
          height: AleraTokens.dividerExtent,
          color: AleraTokens.borderSubtle,
        ),
        _buildFileActionBar(
          context,
          preview: data,
          document: doc,
          hasParsedHunks: hasParsedHunks,
        ),
      ],
    );
  }

  Widget _buildFileToolbar(
    BuildContext context, {
    required String file,
    required GitMergeConflictPreview preview,
    required bool hasParsedHunks,
    required bool hasTextStages,
    required bool aiEnabled,
  }) {
    final kindLabel = preview.isSpecial
        ? 'Special'
        : preview.isBinary
        ? 'Binary'
        : preview.hasDeletedSide
        ? 'Delete/Modify'
        : preview.base == null
        ? 'Add/Add'
        : 'Text Conflict';
    final kindColor = preview.isSpecial || preview.isBinary
        ? AleraTokens.error
        : AleraTokens.warning;

    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space16,
        vertical: AleraTokens.space8,
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              AleraFileIcon(
                pathOrName: file,
                kind: AleraFileIconKind.file,
                size: AleraTokens.iconLg,
              ),
              const SizedBox(width: AleraTokens.space8),
              Expanded(
                child: Text(
                  file,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: AleraTokens.monoCompactStyle.copyWith(
                    color: AleraTokens.foreground,
                    fontWeight: .w600,
                  ),
                ),
              ),
              const SizedBox(width: AleraTokens.space8),
              _MergePill(label: context.tr(kindLabel), color: kindColor),
            ],
          ),
          if (hasTextStages && !preview.hasDeletedSide) ...<Widget>[
            const SizedBox(height: AleraTokens.space8),
            Wrap(
              spacing: AleraTokens.space8,
              runSpacing: AleraTokens.space6,
              crossAxisAlignment: .center,
              children: <Widget>[
                _MergeModeTabs(
                  mode: _viewMode,
                  showConflictsTab: hasParsedHunks,
                  onChanged: _switchViewMode,
                ),
                if (hasParsedHunks) ...<Widget>[
                  OutlinedButton(
                    onPressed: _busy
                        ? null
                        : () => _resolveAllHunks(MergeHunkChoice.current),
                    child: Text(context.tr('Accept All Current')),
                  ),
                  OutlinedButton(
                    onPressed: _busy
                        ? null
                        : () => _resolveAllHunks(MergeHunkChoice.incoming),
                    child: Text(context.tr('Accept All Incoming')),
                  ),
                ],
                OutlinedButton.icon(
                  onPressed: _busy || _generating || !aiEnabled
                      ? null
                      : _generateSuggestion,
                  icon: const Icon(AleraIcons.ai, size: AleraTokens.iconMd),
                  label: Text(context.tr('Suggest Merge with AI')),
                ),
              ],
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildFileBody(
    BuildContext context, {
    required GitMergeConflictPreview preview,
    required GitMergeConflictDocument? document,
    required bool hasParsedHunks,
  }) {
    if (preview.isSpecial) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space24),
          child: Text(
            context.tr(
              'Symlink or submodule conflicts must be resolved manually outside this dialog.',
            ),
            textAlign: .center,
            style: Theme.of(context).textTheme.bodyMedium?.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
        ),
      );
    }
    if (preview.isBinary) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space24),
          child: Text(
            context.tr(
              'Binary conflict file. Accept Current or Accept Incoming to resolve, or resolve externally.',
            ),
            textAlign: .center,
            style: Theme.of(context).textTheme.bodyMedium?.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
        ),
      );
    }
    if (preview.hasDeletedSide) {
      return Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Padding(
            padding: const EdgeInsets.fromLTRB(
              AleraTokens.space16,
              AleraTokens.space12,
              AleraTokens.space16,
              0,
            ),
            child: Text(
              context.tr(
                preview.ours == null
                    ? 'Deleted on current branch'
                    : 'Deleted on incoming branch',
              ),
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                color: AleraTokens.warning,
              ),
            ),
          ),
          Expanded(child: _MergeComparePane(preview: preview)),
        ],
      );
    }
    return switch (_viewMode) {
      _MergeViewMode.conflicts when hasParsedHunks => _MergeHunksPane(
        document: document!,
        busy: _busy,
        onResolveHunk: _resolveHunk,
      ),
      _MergeViewMode.manualEdit => _MergeManualEditorPane(
        controller: _editorController,
        hasMarkers: _manualHasMarkers,
        unparseableNotice: document?.hasUnparseableMarkers ?? false,
      ),
      _ => _MergeComparePane(preview: preview),
    };
  }

  Widget _buildFileActionBar(
    BuildContext context, {
    required GitMergeConflictPreview preview,
    required GitMergeConflictDocument? document,
    required bool hasParsedHunks,
  }) {
    if (preview.isSpecial) {
      return const SizedBox(height: AleraTokens.space8);
    }
    final isDeleteModify = preview.hasDeletedSide;
    final currentLabel = isDeleteModify
        ? (preview.ours == null ? 'Delete File' : 'Keep Current')
        : 'Accept Current';
    final incomingLabel = isDeleteModify
        ? (preview.theirs == null ? 'Delete File' : 'Keep Incoming')
        : 'Accept Incoming';

    final mergedFromHunks =
        _viewMode == _MergeViewMode.conflicts && hasParsedHunks
        ? document!.buildMergedText()
        : null;
    final canSaveManual =
        !_busy &&
        !_generating &&
        !preview.isBinary &&
        !isDeleteModify &&
        _viewMode == _MergeViewMode.manualEdit &&
        !_manualHasMarkers;
    final canApplyHunks =
        !_busy &&
        !_generating &&
        _viewMode == _MergeViewMode.conflicts &&
        mergedFromHunks != null;

    final statusLabel = hasParsedHunks && _viewMode == _MergeViewMode.conflicts
        ? (
            context.trTemplate('{resolved} / {total} Resolved', {
              'resolved': document!.resolvedCount.toString(),
              'total': document.hunkCount.toString(),
            }),
            document.allResolved ? AleraTokens.success : AleraTokens.warning,
          )
        : _viewMode == _MergeViewMode.manualEdit && !preview.isBinary
        ? (
            context.tr(
              _manualHasMarkers
                  ? 'Conflict markers are still present in the editor.'
                  : 'Merged result has no conflict markers.',
            ),
            _manualHasMarkers ? AleraTokens.error : AleraTokens.success,
          )
        : isDeleteModify
        ? (
            context.tr('Choose a side to keep or delete this file.'),
            AleraTokens.foregroundMuted,
          )
        : null;

    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space16,
        vertical: AleraTokens.space8,
      ),
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: <Widget>[
          if (statusLabel case (final text, final color)) ...<Widget>[
            Text(
              text,
              maxLines: 2,
              overflow: .ellipsis,
              style: Theme.of(context).textTheme.labelSmall?.copyWith(
                color: color,
              ),
            ),
            const SizedBox(height: AleraTokens.space6),
          ],
          Wrap(
            alignment: .end,
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space6,
            children: <Widget>[
              OutlinedButton(
                onPressed: _busy || _generating
                    ? null
                    : () => _acceptWholeFile(true),
                child: Text(context.tr(currentLabel)),
              ),
              OutlinedButton(
                onPressed: _busy || _generating
                    ? null
                    : () => _acceptWholeFile(false),
                child: Text(context.tr(incomingLabel)),
              ),
              if (_viewMode == _MergeViewMode.conflicts && hasParsedHunks)
                FilledButton(
                  key: const ValueKey<String>('merge-apply-hunks-button'),
                  onPressed: canApplyHunks
                      ? () => _saveResolvedContent(mergedFromHunks)
                      : null,
                  child: Text(context.tr('Apply & Mark Resolved')),
                )
              else if (_viewMode == _MergeViewMode.manualEdit &&
                  !preview.isBinary &&
                  !isDeleteModify)
                FilledButton(
                  key: const ValueKey<String>('merge-save-manual-button'),
                  onPressed: canSaveManual
                      ? () => _saveResolvedContent(_editorController.text)
                      : null,
                  child: Text(context.tr('Save & Mark Resolved')),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

class const _MergeFileRail({
  required final List<String> files,
  required final String? selectedFile,
  required final bool busy,
  required final ValueChanged<String> onSelect,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (files.isEmpty) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space16),
          child: Text(
            context.tr('No unresolved conflicts'),
            textAlign: .center,
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: AleraTokens.foregroundFaint,
            ),
          ),
        ),
      );
    }
    return ListView.builder(
      padding: const EdgeInsets.symmetric(vertical: AleraTokens.space6),
      itemCount: files.length,
      itemBuilder: (context, index) {
        final file = files[index];
        final selected = file == selectedFile;
        final baseName = p.posix.basename(file);
        final dirName = p.posix.dirname(file);
        return InkWell(
          key: ValueKey<String>('merge-conflict-file:$file'),
          onTap: busy ? null : () => onSelect(file),
          child: Container(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space12,
              vertical: AleraTokens.space8,
            ),
            decoration: BoxDecoration(
              color: selected ? AleraTokens.accentSubtle : Colors.transparent,
              border: Border(
                left: BorderSide(
                  width: 2,
                  color: selected ? AleraTokens.warning : Colors.transparent,
                ),
              ),
            ),
            child: Row(
              children: <Widget>[
                AleraFileIcon(
                  pathOrName: file,
                  kind: AleraFileIconKind.file,
                  size: AleraTokens.iconMd,
                ),
                const SizedBox(width: AleraTokens.space8),
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: <Widget>[
                      Text(
                        baseName,
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: Theme.of(context).textTheme.bodySmall?.copyWith(
                          color: selected
                              ? AleraTokens.foreground
                              : AleraTokens.foregroundMuted,
                          fontWeight: selected ? .w600 : .w400,
                        ),
                      ),
                      if (dirName != '.')
                        Text(
                          dirName,
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: AleraTokens.labelMicroFaintStyle,
                        ),
                    ],
                  ),
                ),
                const SizedBox(width: AleraTokens.space6),
                Text(
                  'C',
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: AleraTokens.warning,
                    fontWeight: .w700,
                  ),
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

class const _MergeModeTabs({
  required final _MergeViewMode mode,
  required final bool showConflictsTab,
  required final ValueChanged<_MergeViewMode> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final segments = <ButtonSegment<_MergeViewMode>>[
      if (showConflictsTab)
        ButtonSegment<_MergeViewMode>(
          value: _MergeViewMode.conflicts,
          label: Text(context.tr('Conflicts')),
        ),
      ButtonSegment<_MergeViewMode>(
        value: _MergeViewMode.compare,
        label: Text(context.tr('Compare')),
      ),
      ButtonSegment<_MergeViewMode>(
        value: _MergeViewMode.manualEdit,
        label: Text(context.tr('Manual Edit')),
      ),
    ];
    final effective = !showConflictsTab && mode == _MergeViewMode.conflicts
        ? _MergeViewMode.compare
        : mode;
    return SegmentedButton<_MergeViewMode>(
      showSelectedIcon: false,
      segments: segments,
      selected: <_MergeViewMode>{effective},
      onSelectionChanged: (selection) {
        if (selection.isNotEmpty) {
          onChanged(selection.first);
        }
      },
    );
  }
}

class const _MergeHunksPane({
  required final GitMergeConflictDocument document,
  required final bool busy,
  required final void Function(int index, MergeHunkChoice? choice) onResolveHunk,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final total = document.hunkCount;
    return ListView.builder(
      padding: const EdgeInsets.all(AleraTokens.space12),
      itemCount: document.segments.length,
      itemBuilder: (context, index) {
        final segment = document.segments[index];
        return switch (segment) {
          GitMergeTextSegment(:final text) => _MergeContextBlock(text: text),
          GitMergeConflictHunk hunk => _MergeHunkCard(
            hunk: hunk,
            totalHunks: total,
            busy: busy,
            onResolve: (choice) => onResolveHunk(hunk.index, choice),
          ),
        };
      },
    );
  }
}

class const _MergeContextBlock({required final String text})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final trimmed = text.endsWith('\n')
        ? text.substring(0, text.length - 1)
        : text;
    if (trimmed.isEmpty) {
      return const SizedBox.shrink();
    }
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space8,
        vertical: AleraTokens.space4,
      ),
      child: SelectableText(
        trimmed,
        style: AleraTokens.monoCompactStyle.copyWith(
          color: AleraTokens.foregroundFaint,
        ),
      ),
    );
  }
}

class const _MergeHunkCard({
  required final GitMergeConflictHunk hunk,
  required final int totalHunks,
  required final bool busy,
  required final ValueChanged<MergeHunkChoice?> onResolve,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final resolved = hunk.choice != null;
    final headerColor = resolved ? AleraTokens.success : AleraTokens.warning;
    return Container(
      margin: const EdgeInsets.symmetric(vertical: AleraTokens.space6),
      decoration: BoxDecoration(
        color: AleraTokens.bg,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        border: Border.all(
          color: resolved ? AleraTokens.success : AleraTokens.border,
        ),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Container(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space6,
            ),
            decoration: const BoxDecoration(
              color: AleraTokens.surfaceVariant,
              borderRadius: BorderRadius.vertical(
                top: Radius.circular(AleraTokens.radiusMd),
              ),
              border: Border(
                bottom: BorderSide(color: AleraTokens.borderSubtle),
              ),
            ),
            child: Wrap(
              spacing: AleraTokens.space6,
              runSpacing: AleraTokens.space4,
              crossAxisAlignment: .center,
              children: <Widget>[
                Text(
                  context.trTemplate('Conflict {current} of {total}', {
                    'current': (hunk.index + 1).toString(),
                    'total': totalHunks.toString(),
                  }),
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: headerColor,
                    fontWeight: .w600,
                  ),
                ),
                TextButton(
                  key: ValueKey<String>('merge-hunk-${hunk.index}-current'),
                  onPressed: busy ? null : () => onResolve(MergeHunkChoice.current),
                  child: Text(context.tr('Accept Current')),
                ),
                TextButton(
                  key: ValueKey<String>('merge-hunk-${hunk.index}-incoming'),
                  onPressed: busy
                      ? null
                      : () => onResolve(MergeHunkChoice.incoming),
                  child: Text(context.tr('Accept Incoming')),
                ),
                TextButton(
                  key: ValueKey<String>('merge-hunk-${hunk.index}-both'),
                  onPressed: busy
                      ? null
                      : () => onResolve(MergeHunkChoice.bothCurrentFirst),
                  child: Text(context.tr('Accept Both')),
                ),
                if (hunk.base != null)
                  TextButton(
                    onPressed: busy
                        ? null
                        : () => onResolve(MergeHunkChoice.base),
                    child: Text(context.tr('Keep Base')),
                  ),
                if (resolved)
                  TextButton(
                    onPressed: busy ? null : () => onResolve(null),
                    child: Text(context.tr('Undo')),
                  ),
              ],
            ),
          ),
          if (resolved)
            _MergeCodeSection(
              label: context.tr('Resolved Output'),
              content: hunk.resolvedText!,
              tint: AleraTokens.codexDiffAdditionBackground,
              accent: AleraTokens.success,
            )
          else ...<Widget>[
            _MergeCodeSection(
              label: hunk.oursLabel.isEmpty
                  ? context.tr('Current (Ours)')
                  : '${context.tr('Current (Ours)')} (${hunk.oursLabel})',
              content: hunk.ours,
              tint: AleraTokens.codexDiffAdditionBackground,
              accent: AleraTokens.info,
            ),
            if (hunk.base != null)
              _MergeCodeSection(
                label: context.tr('Base'),
                content: hunk.base!,
                tint: AleraTokens.surface,
                accent: AleraTokens.foregroundFaint,
              ),
            _MergeCodeSection(
              label: hunk.theirsLabel.isEmpty
                  ? context.tr('Incoming (Theirs)')
                  : '${context.tr('Incoming (Theirs)')} (${hunk.theirsLabel})',
              content: hunk.theirs,
              tint: AleraTokens.codexDiffDeletionBackground,
              accent: AleraTokens.warning,
            ),
          ],
        ],
      ),
    );
  }
}

class const _MergeCodeSection({
  required final String label,
  required final String content,
  required final Color tint,
  required final Color accent,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final display = content.endsWith('\n')
        ? content.substring(0, content.length - 1)
        : content;
    return Container(
      padding: const EdgeInsets.all(AleraTokens.space8),
      decoration: BoxDecoration(
        color: tint,
        border: Border(left: BorderSide(width: 2, color: accent)),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Text(
            label,
            style: Theme.of(context).textTheme.labelSmall?.copyWith(color: accent),
          ),
          const SizedBox(height: AleraTokens.space4),
          SelectableText(
            display,
            style: AleraTokens.monoCompactStyle.copyWith(
              color: AleraTokens.foreground,
            ),
          ),
        ],
      ),
    );
  }
}

class const _MergeComparePane({required final GitMergeConflictPreview preview})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space12),
      child: Row(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Expanded(
            child: _MergeStageColumn(
              label: context.tr('Current (Ours)'),
              accent: AleraTokens.info,
              content: preview.ours,
            ),
          ),
          if (preview.base != null) ...<Widget>[
            const SizedBox(width: AleraTokens.space8),
            Expanded(
              child: _MergeStageColumn(
                label: context.tr('Base'),
                accent: AleraTokens.foregroundMuted,
                content: preview.base,
              ),
            ),
          ],
          const SizedBox(width: AleraTokens.space8),
          Expanded(
            child: _MergeStageColumn(
              label: context.tr('Incoming (Theirs)'),
              accent: AleraTokens.warning,
              content: preview.theirs,
            ),
          ),
        ],
      ),
    );
  }
}

class const _MergeStageColumn({
  required final String label,
  required final Color accent,
  required final String? content,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: AleraTokens.bg,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        border: Border.all(color: AleraTokens.borderSubtle),
      ),
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Container(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space6,
            ),
            decoration: const BoxDecoration(
              color: AleraTokens.surfaceVariant,
              borderRadius: BorderRadius.vertical(
                top: Radius.circular(AleraTokens.radiusMd),
              ),
              border: Border(
                bottom: BorderSide(color: AleraTokens.borderSubtle),
              ),
            ),
            child: Text(
              label,
              style: Theme.of(context).textTheme.labelSmall?.copyWith(
                color: accent,
                fontWeight: .w600,
              ),
            ),
          ),
          Expanded(
            child: SingleChildScrollView(
              padding: const EdgeInsets.all(AleraTokens.space8),
              child: SelectableText(
                content ?? context.tr('(deleted)'),
                style: AleraTokens.monoCompactStyle.copyWith(
                  color: content == null
                      ? AleraTokens.foregroundFaint
                      : AleraTokens.foreground,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class const _MergeManualEditorPane({
  required final TextEditingController controller,
  required final bool hasMarkers,
  required final bool unparseableNotice,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space12),
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Text(
            context.tr(
              unparseableNotice
                  ? 'Conflict markers could not be parsed cleanly. Edit the merged result manually.'
                  : 'Edit the merged content directly, then save to mark the file resolved.',
            ),
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: unparseableNotice
                  ? AleraTokens.warning
                  : AleraTokens.foregroundMuted,
            ),
          ),
          const SizedBox(height: AleraTokens.space8),
          Expanded(
            child: TextField(
              key: const ValueKey<String>('merge-manual-editor'),
              controller: controller,
              expands: true,
              maxLines: null,
              minLines: null,
              textAlignVertical: .top,
              style: AleraTokens.monoCompactStyle.copyWith(
                color: AleraTokens.foreground,
              ),
              cursorColor: AleraTokens.foreground,
              decoration: InputDecoration(
                filled: true,
                fillColor: AleraTokens.bg,
                contentPadding: const EdgeInsets.all(AleraTokens.space12),
                border: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                  borderSide: BorderSide(
                    color: hasMarkers ? AleraTokens.error : AleraTokens.border,
                  ),
                ),
                enabledBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                  borderSide: BorderSide(
                    color: hasMarkers ? AleraTokens.error : AleraTokens.border,
                  ),
                ),
                focusedBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                  borderSide: BorderSide(
                    color: hasMarkers ? AleraTokens.error : AleraTokens.accent,
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class const _MergeCompletePane({
  required final TextEditingController controller,
  required final bool busy,
  required final VoidCallback onComplete,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: AleraTokens.emptyStateMaxWidth),
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space24),
          child: Column(
            mainAxisSize: .min,
            crossAxisAlignment: .stretch,
            children: <Widget>[
              const Icon(
                AleraIcons.check,
                size: AleraTokens.space32,
                color: AleraTokens.success,
              ),
              const SizedBox(height: AleraTokens.space12),
              Text(
                context.tr('All Conflicts Resolved'),
                textAlign: .center,
                style: theme.textTheme.titleMedium?.copyWith(
                  color: AleraTokens.foreground,
                ),
              ),
              const SizedBox(height: AleraTokens.space6),
              Text(
                context.tr(
                  'All merge conflicts are resolved. Commit to complete the merge.',
                ),
                textAlign: .center,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              const SizedBox(height: AleraTokens.space16),
              Text(
                context.tr('Merge Commit Message'),
                style: theme.textTheme.labelMedium?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
              const SizedBox(height: AleraTokens.space6),
              TextField(
                key: const ValueKey<String>('merge-commit-message-field'),
                controller: controller,
                enabled: !busy,
                minLines: 2,
                maxLines: 5,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foreground,
                ),
                onSubmitted: (_) => onComplete(),
                decoration: InputDecoration(
                  filled: true,
                  fillColor: AleraTokens.bg,
                  border: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                    borderSide: const BorderSide(color: AleraTokens.border),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class const _MergeErrorStrip({required final String message})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space16,
        vertical: AleraTokens.space8,
      ),
      color: AleraTokens.codexDiffDeletionBackground,
      child: Text(
        context.tr(message),
        style: Theme.of(context).textTheme.bodySmall?.copyWith(
          color: AleraTokens.error,
        ),
      ),
    );
  }
}

class const _MergePill({
  required final String label,
  required final Color color,
  final bool mono = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space8,
        vertical: AleraTokens.space2,
      ),
      decoration: BoxDecoration(
        color: AleraTokens.surfaceVariant,
        borderRadius: BorderRadius.circular(AleraTokens.radiusPill),
        border: Border.all(color: AleraTokens.borderSubtle),
      ),
      child: Text(
        label,
        maxLines: 1,
        overflow: .ellipsis,
        style: (mono
                ? AleraTokens.monoCompactStyle
                : Theme.of(context).textTheme.labelSmall)
            ?.copyWith(color: color),
      ),
    );
  }
}

Future<bool?> _showAiMergeReviewDialog(
  BuildContext context, {
  required AiAssistMergeSuggestion suggestion,
  required String? modelLabel,
}) {
  return showDialog<bool>(
    context: context,
    builder: (dialogContext) => AleraDialog(
      maxWidth: AleraTokens.dialogTerminalWidth,
      maxHeight: AleraTokens.dialogMaxHeight,
      child: Padding(
        padding: const EdgeInsets.all(AleraTokens.space16),
        child: Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            Text(
              dialogContext.tr('AI Merge Suggestion'),
              style: Theme.of(dialogContext).textTheme.titleMedium?.copyWith(
                color: AleraTokens.foreground,
              ),
            ),
            if (modelLabel != null && modelLabel.isNotEmpty) ...<Widget>[
              const SizedBox(height: AleraTokens.space4),
              Text(
                modelLabel,
                style: Theme.of(dialogContext).textTheme.labelSmall?.copyWith(
                  color: AleraTokens.foregroundFaint,
                ),
              ),
            ],
            if (suggestion.explanation.isNotEmpty) ...<Widget>[
              const SizedBox(height: AleraTokens.space8),
              Text(
                suggestion.explanation,
                style: Theme.of(dialogContext).textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
              ),
            ],
            const SizedBox(height: AleraTokens.space12),
            Expanded(
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: AleraTokens.bg,
                  borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                  border: Border.all(color: AleraTokens.borderSubtle),
                ),
                child: SingleChildScrollView(
                  padding: const EdgeInsets.all(AleraTokens.space12),
                  child: SelectableText(
                    suggestion.merged,
                    style: AleraTokens.monoCompactStyle.copyWith(
                      color: AleraTokens.foreground,
                    ),
                  ),
                ),
              ),
            ),
            const SizedBox(height: AleraTokens.space8),
            Text(
              dialogContext.tr(
                'Suggestion only. No files or Git index have been changed.',
              ),
              style: Theme.of(dialogContext).textTheme.labelSmall?.copyWith(
                color: AleraTokens.foregroundFaint,
              ),
            ),
            const SizedBox(height: AleraTokens.space12),
            Row(
              mainAxisAlignment: .end,
              children: <Widget>[
                TextButton(
                  onPressed: () async {
                    await Clipboard.setData(
                      ClipboardData(text: suggestion.merged),
                    );
                    if (dialogContext.mounted) {
                      Navigator.of(dialogContext).pop(false);
                    }
                  },
                  child: Text(dialogContext.tr('Copy Merged Text')),
                ),
                const SizedBox(width: AleraTokens.space8),
                TextButton(
                  onPressed: () => Navigator.of(dialogContext).pop(false),
                  child: Text(dialogContext.tr('Close')),
                ),
                const SizedBox(width: AleraTokens.space8),
                FilledButton(
                  onPressed: () => Navigator.of(dialogContext).pop(true),
                  child: Text(dialogContext.tr('Apply to Editor')),
                ),
              ],
            ),
          ],
        ),
      ),
    ),
  );
}
