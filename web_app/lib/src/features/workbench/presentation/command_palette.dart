import 'dart:async';
import 'dart:math' as math;

import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/typed_path.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_command.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// One line of a palette.
class const PaletteEntry({
  required final String title,
  required final IconData icon,
  required final VoidCallback onSelected,
  final String detail = '',

  /// Finds the entry as well, but is not shown.
  final String keywords = '',

  /// Its keyboard shortcut.
  final String? shortcut,
});

/// The entries whose words all occur in the title or the detail, those that
/// match the title first.
List<PaletteEntry> matchingEntries(List<PaletteEntry> entries, String query) {
  final words = query.toLowerCase().split(RegExp(r'\s+'))
    ..removeWhere((word) => word.isEmpty);
  if (words.isEmpty) return entries;
  final byTitle = <PaletteEntry>[];
  final byDetail = <PaletteEntry>[];
  for (final entry in entries) {
    final title = entry.title.toLowerCase();
    if (words.every(title.contains)) {
      byTitle.add(entry);
    } else if (words.every(
      '$title ${entry.detail} ${entry.keywords}'.toLowerCase().contains,
    )) {
      byDetail.add(entry);
    }
  }
  return [...byTitle, ...byDetail];
}

/// Runs one of [entries], found by typing a part of its name.
class const CommandPalette({
  super.key,
  required final List<PaletteEntry> entries,
  final String hint = 'Type a command or a workspace',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _Palette(
    hint: hint,
    empty: 'Nothing matches.',
    results: (_, query) => AsyncData(matchingEntries(entries, query)),
  );
}

/// Opens a file of the workspace by a part of its path, or a file of any
/// workspace by its whole path. Both may end in a line, such as `:12`.
class const QuickOpen({
  super.key,
  required final String runtimeId,

  /// Null while no workspace is open.
  required final String? workspaceId,
  required final IconData icon,

  /// The folders of the workspaces of this Host by their id.
  required final Map<String, String> folders,
  required final void Function(String workspaceId, WorkbenchDocument document)
  onOpen,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _Palette(
    hint: 'Search files by name, or paste a path',
    empty: 'No matching files.',
    again: WorkbenchCommand.quickOpen,
    results: (ref, query) {
      final workspaceId = this.workspaceId;
      if (workspaceId == null) {
        return _unavailable(
          StateError('Open a workspace to search its files.'),
        );
      }
      final connection = ref.watch(hostConnectionProvider(runtimeId));
      if (connection.error case final error? when !connection.isLoading) {
        return _unavailable(error);
      }
      final client = connection.value;
      if (client == null || connection.isLoading) {
        return _unavailable(StateError('Waiting for the Host to connect.'));
      }
      if (!client.supportsCodexWorkspaceFiles) {
        return _unavailable(
          UnsupportedError(
            'Update the paired Alera runtime to browse workspace files.',
          ),
        );
      }
      // Held here so that changing the query keeps the same index.
      ref.watch(workspaceFileIndexProvider(runtimeId, workspaceId));
      final typed = TypedPath.parse(query);
      if (typed != null && typed.isWhole) return _whole(typed);
      final name = typed?.path ?? query;
      return ref
          .watch(workspaceFileSearchProvider(runtimeId, workspaceId, name))
          .whenData(
            (matches) => [
              for (final match in matches)
                PaletteEntry(
                  title: match.relativePath.split('/').last,
                  detail: match.relativePath,
                  icon: icon,
                  onSelected: () => onOpen(
                    workspaceId,
                    .new(path: match.relativePath, line: typed?.line),
                  ),
                ),
            ],
          );
    },
  );

  /// Why nothing can be searched.
  static AsyncValue<List<PaletteEntry>> _unavailable(Object reason) =>
      AsyncError(reason, .empty);

  /// The file of a whole path, in the innermost workspace that has it.
  AsyncValue<List<PaletteEntry>> _whole(TypedPath typed) {
    String? workspace;
    String? path;
    for (final MapEntry(:key, :value) in folders.entries) {
      final found = typed.within(value);
      if (found != null && (path == null || found.length < path.length)) {
        workspace = key;
        path = found;
      }
    }
    if (workspace == null || path == null) {
      return AsyncError(
        StateError('This path is not in a workspace of this Host.'),
        .empty,
      );
    }
    final (to, document) = (
      workspace,
      WorkbenchDocument(path: path, line: typed.line),
    );
    return AsyncData([
      .new(
        title: document.name,
        detail: typed.path,
        icon: icon,
        onSelected: () => onOpen(to, document),
      ),
    ]);
  }
}

class const _Palette({
  required final String hint,
  required final String empty,
  required final AsyncValue<List<PaletteEntry>> Function(
    WidgetRef ref,
    String query,
  )
  results,

  /// The command that opened it. Its shortcut leads back to the input.
  final WorkbenchCommand? again,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_Palette> createState() => _PaletteState();
}

class _PaletteState extends ConsumerState<_Palette> {
  static const _rowHeight = 40.0;
  static const _typingPause = Duration(milliseconds: 80);

  final _scroll = ScrollController();
  final _input = TextEditingController();
  final _focus = FocusNode();
  List<PaletteEntry> _entries = const [];
  Timer? _typing;
  String _query = '';
  int _selected = 0;

  @override
  void dispose() {
    _typing?.cancel();
    _scroll.dispose();
    _input.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _searchLater(String text) {
    _typing?.cancel();
    _typing = Timer(
      _typingPause,
      () => setState(() {
        _query = text.trim();
        _selected = 0;
      }),
    );
  }

  void _step(int by) {
    if (_entries.isEmpty) return;
    setState(() => _selected = (_selected + by) % _entries.length);
    final top = _selected * _rowHeight;
    final position = _scroll.position;
    if (top < position.pixels) {
      position.jumpTo(top);
    } else if (top + _rowHeight >
        position.pixels + position.viewportDimension) {
      position.jumpTo(top + _rowHeight - position.viewportDimension);
    }
  }

  void _run(PaletteEntry entry) {
    Navigator.of(context).pop();
    entry.onSelected();
  }

  void _backToInput() {
    _focus.requestFocus();
    _input.selection = .new(baseOffset: 0, extentOffset: _input.text.length);
  }

  @override
  Widget build(BuildContext context) {
    final results = widget.results(ref, _query);
    // What was found before must not open while nothing can be searched.
    _entries = results.hasError && !results.isLoading
        ? const []
        : results.value ?? _entries;
    if (_selected >= _entries.length) _selected = 0;
    return Dialog(
      alignment: const Alignment(0, -0.5),
      child: SizedBox(
        width: AleraWebTokens.paletteWidth,
        height: AleraWebTokens.paletteHeight,
        child: CallbackShortcuts(
          bindings: {
            const SingleActivator(LogicalKeyboardKey.arrowDown): () => _step(1),
            const SingleActivator(LogicalKeyboardKey.arrowUp): () => _step(-1),
            for (final binding
                in widget.again?.bindings ?? const <KeyBinding>[])
              SingleActivator(
                binding.key,
                control: binding.mod && defaultTargetPlatform != .macOS,
                meta: binding.mod && defaultTargetPlatform == .macOS,
              ): _backToInput,
          },
          child: Column(
            crossAxisAlignment: .stretch,
            children: [
              Padding(
                padding: const EdgeInsets.all(AleraTokens.space8),
                child: TextField(
                  autofocus: true,
                  controller: _input,
                  focusNode: _focus,
                  decoration: InputDecoration(
                    hintText: context.tr(widget.hint),
                  ),
                  onChanged: _searchLater,
                  onSubmitted: (_) {
                    if (_entries.isNotEmpty) _run(_entries[_selected]);
                  },
                ),
              ),
              SizedBox(
                height: 1,
                child: results.isLoading
                    ? const LinearProgressIndicator()
                    : const Divider(),
              ),
              Expanded(
                child: switch (results) {
                  AsyncValue(isLoading: false, error: final error?) =>
                    AleraEmptyState(message: context.tr(errorText(error))),
                  _ when _entries.isEmpty && !results.isLoading =>
                    AleraEmptyState(message: context.tr(widget.empty)),
                  _ => ListView.builder(
                    controller: _scroll,
                    itemExtent: _rowHeight,
                    itemCount: _entries.length,
                    itemBuilder: (_, index) => _row(index),
                  ),
                },
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _row(int index) {
    final entry = _entries[index];
    final text = Theme.of(context).textTheme;
    final muted = text.bodySmall?.copyWith(color: AleraTokens.foregroundMuted);
    return Material(
      color: index == _selected ? AleraTokens.accentSubtle : Colors.transparent,
      child: InkWell(
        onTap: () => _run(entry),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
          child: Row(
            spacing: AleraTokens.space8,
            children: [
              Icon(
                entry.icon,
                size: AleraTokens.space16,
                color: AleraTokens.foregroundMuted,
              ),
              // A long name must not push the row over its edge.
              ConstrainedBox(
                constraints: BoxConstraints(
                  maxWidth: math.min(
                    240,
                    MediaQuery.sizeOf(context).width * 0.4,
                  ),
                ),
                child: Text(
                  entry.title,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: text.bodyMedium,
                ),
              ),
              Expanded(
                child: Text(
                  entry.detail,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: muted,
                ),
              ),
              if (entry.shortcut case final shortcut?)
                Text(shortcut, style: muted),
            ],
          ),
        ),
      ),
    );
  }
}
