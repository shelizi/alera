import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:xterm2/xterm.dart';

/// Finds text in what the terminal still remembers.
class const TerminalSearchBar({
  super.key,
  required final Terminal terminal,
  required final TerminalController controller,
  required final ScrollController scroll,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<TerminalSearchBar> createState() => _TerminalSearchBarState();
}

class _TerminalSearchBarState extends State<TerminalSearchBar> {
  static const _width = 220.0;

  final _query = TextEditingController();
  final _focus = FocusNode();
  List<TerminalSearchMatch> _matches = const [];
  int _current = 0;
  bool _matchCase = false;

  @override
  void initState() {
    super.initState();
    // Autofocus would leave the keyboard with the terminal.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    widget.controller.clearSearchHighlights();
    _query.dispose();
    super.dispose();
  }

  void _find() {
    final matches = widget.terminal.search(
      _query.text,
      caseSensitive: _matchCase,
    );
    // The newest output is at the end.
    _show(matches, matches.length - 1);
  }

  void _show(List<TerminalSearchMatch> matches, int current) {
    setState(() {
      _matches = matches;
      _current = current;
    });
    widget.controller.setSearchHighlights(widget.terminal.buffer, [
      for (final match in matches) match.range,
    ], currentIndex: current < 0 ? 0 : current);
    if (matches.isEmpty || !widget.scroll.hasClients) return;
    final position = widget.scroll.position;
    final lines = widget.terminal.buffer.lines.length;
    final line = matches[current].range.begin.y;
    final height = position.maxScrollExtent + position.viewportDimension;
    position.jumpTo(
      (height * line / lines - position.viewportDimension / 2).clamp(
        position.minScrollExtent,
        position.maxScrollExtent,
      ),
    );
  }

  void _step(int by) {
    if (_matches.isEmpty) return;
    _show(_matches, (_current + by) % _matches.length);
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.escape): widget.onClose,
      const SingleActivator(LogicalKeyboardKey.enter): () => _step(-1),
      const SingleActivator(LogicalKeyboardKey.enter, shift: true): () =>
          _step(1),
    },
    child: Align(
      alignment: .topRight,
      heightFactor: 1,
      child: Material(
        color: AleraTokens.surfaceElevated,
        shape: RoundedRectangleBorder(
          borderRadius: .circular(AleraTokens.radiusLg),
          side: const BorderSide(color: AleraTokens.border),
        ),
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space4),
          child: Row(
            mainAxisSize: .min,
            spacing: AleraTokens.space4,
            children: [
              Flexible(
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: _width),
                  child: TextField(
                    controller: _query,
                    focusNode: _focus,
                    decoration: InputDecoration(
                      hintText: context.tr('Find in terminal'),
                    ),
                    onChanged: (_) => _find(),
                  ),
                ),
              ),
              Text(
                _query.text.isEmpty
                    ? ''
                    : _matches.isEmpty
                    ? context.tr('No results')
                    : '${_current + 1}/${_matches.length}',
                style: Theme.of(context).textTheme.bodySmall,
              ),
              IconAction(
                tooltip: 'Match Case',
                icon: LucideIcons.caseSensitive,
                selected: _matchCase,
                iconSize: AleraWebTokens.iconMd,
                onPressed: () {
                  _matchCase = !_matchCase;
                  _find();
                },
              ),
              IconAction(
                tooltip: 'Previous Match',
                icon: LucideIcons.chevronUp,
                onPressed: () => _step(-1),
              ),
              IconAction(
                tooltip: 'Next Match',
                icon: LucideIcons.chevronDown,
                onPressed: () => _step(1),
              ),
              IconAction(
                tooltip: 'Close Search',
                icon: LucideIcons.x,
                onPressed: widget.onClose,
              ),
            ],
          ),
        ),
      ),
    ),
  );
}
