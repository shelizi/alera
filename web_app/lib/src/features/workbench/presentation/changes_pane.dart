import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/committed_changes.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/domain/diff_options.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/diff_view.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The changes of one file, or of all files of a commit, with the desktop's ways
/// to look at them.
class const ChangesPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final WorkbenchDocument document,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<ChangesPane> createState() => _ChangesPaneState();
}

class _ChangesPaneState extends ConsumerState<ChangesPane> {
  final _navigator = DiffNavigator();

  @override
  void dispose() {
    _navigator.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final document = widget.document;
    final options = ref.watch(
      workbenchLayoutControllerProvider.select((layout) => layout.diff),
    );
    final client = ref.watch(hostConnectionProvider(widget.runtimeId)).value;
    final canShowFile =
        (document.commit != null ||
            (client?.supportsWorkspaceGitDiffArea ?? false)) &&
        (client?.supportsWorkspaceGitFullContext ?? false);
    final wholeFile = canShowFile && options.wholeFile;
    final all = document.isWholeCommit;
    final (value, refresh) = all
        ? _allFiles(wholeFile: wholeFile)
        : _oneFile(wholeFile: wholeFile);
    void show(DiffOptions options) =>
        ref.read(workbenchLayoutControllerProvider.notifier).showDiffs(options);
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        DocumentBar(
          path: all ? context.tr('All changes') : document.path,
          detail: switch (document) {
            _ when all => switch (value.value) {
              (:final files, :final total) when files.length < total =>
                '${files.length}/$total',
              _ => null,
            },
            WorkbenchDocument(:final area?) => context.tr(area.label),
            WorkbenchDocument(:final commit?) => commit.substring(0, 7),
            _ => null,
          },
          actions: [
            Builder(
              builder: (button) => _action(
                'Whitespace Comparison',
                LucideIcons.pilcrow,
                () => showMenuBelow(button, [
                  for (final mode in DiffWhitespace.values)
                    MenuEntry.checked(
                      label: mode.label,
                      checked: mode == options.whitespace,
                      onSelected: () =>
                          show(options.copyWith(whitespace: mode)),
                    ),
                ]),
                selected: options.whitespace != .normal,
              ),
            ),
            ListenableBuilder(
              listenable: _navigator,
              builder: (context, _) => Row(
                children: [
                  _action(
                    'Previous Difference',
                    LucideIcons.arrowUp,
                    _navigator.canMove(-1) ? () => _navigator.move(-1) : null,
                  ),
                  if (_navigator.count > 0)
                    Text(
                      '${(_navigator.selected ?? -1) + 1}/${_navigator.count}',
                      style: Theme.of(context).textTheme.labelSmall,
                    ),
                  _action(
                    'Next Difference',
                    LucideIcons.arrowDown,
                    _navigator.canMove(1) ? () => _navigator.move(1) : null,
                  ),
                ],
              ),
            ),
            if (canShowFile)
              _action(
                options.wholeFile
                    ? 'Switch to Diff Only'
                    : 'Switch to Full File View',
                options.wholeFile ? LucideIcons.fileDiff : LucideIcons.file,
                () => show(options.copyWith(wholeFile: !options.wholeFile)),
              ),
            _action(
              options.wordWrap ? 'Disable Word Wrap' : 'Enable Word Wrap',
              LucideIcons.wrapText,
              () => show(options.copyWith(wordWrap: !options.wordWrap)),
              selected: options.wordWrap,
            ),
            _action(
              options.sideBySide
                  ? 'Switch to Single-Column View'
                  : 'Switch to Side-by-Side View',
              options.sideBySide ? LucideIcons.rows2 : LucideIcons.columns2,
              () => show(options.copyWith(sideBySide: !options.sideBySide)),
            ),
            if (!all)
              _action(
                'Open File',
                LucideIcons.externalLink,
                () => widget.onOpen(.new(path: document.path)),
              ),
            _action('Refresh Changes', LucideIcons.refreshCw, refresh),
          ],
        ),
        Expanded(
          child: documentContent(
            value,
            (changes) => DiffView(
              files: changes.files,
              showPaths: all,
              options: options,
              navigator: _navigator,
            ),
          ),
        ),
      ],
    );
  }

  (AsyncValue<PatchList>, VoidCallback) _oneFile({required bool wholeFile}) {
    final document = widget.document;
    final changes = workspaceFileChangesProvider(
      widget.runtimeId,
      widget.workspaceId,
      document,
      wholeFile: wholeFile,
    );
    return (
      ref
          .watch(changes)
          .whenData(
            (diff) => (
              files: [
                (
                  path: document.path,
                  patch: diff.patch,
                  truncated: diff.truncated,
                ),
              ],
              total: 1,
            ),
          ),
      () => ref.invalidate(changes),
    );
  }

  (AsyncValue<PatchList>, VoidCallback) _allFiles({required bool wholeFile}) {
    final changes = committedPatchesProvider(
      widget.runtimeId,
      widget.workspaceId,
      commit: widget.document.commit!,
      baseCommit: widget.document.baseCommit,
      wholeFile: wholeFile,
    );
    return (ref.watch(changes), () => ref.invalidate(changes));
  }

  Widget _action(
    String tooltip,
    IconData icon,
    VoidCallback? onPressed, {
    bool selected = false,
  }) => IconAction(
    tooltip: tooltip,
    icon: icon,
    selected: selected,
    size: AleraWebTokens.iconButtonSize,
    onPressed: onPressed,
  );
}
