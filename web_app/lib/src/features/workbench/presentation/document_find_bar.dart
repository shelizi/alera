import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
import 'package:alera_web/src/features/workbench/presentation/document_text_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Finds and replaces text in the file being edited.
class const DocumentFindBar({
  super.key,
  required final DocumentTextController text,

  /// Focuses the search field, which the editor does on every Find.
  required final FocusNode focusNode,

  /// Scrolls to the match that was just selected.
  required final VoidCallback onReveal,
  required final VoidCallback onClose,
  required final bool replace,
}) extends StatefulWidget {
  @override
  State<DocumentFindBar> createState() => _DocumentFindBarState();
}

class _DocumentFindBarState extends State<DocumentFindBar> {
  static const _width = 420.0;

  late final _query = TextEditingController(text: _selected());
  final _replacement = TextEditingController();
  late bool _replace = widget.replace;
  late String _searched = widget.text.text;
  bool _matchCase = false;
  List<MobileWorkspaceTextHit> _hits = const [];
  int _current = -1;

  /// A selected word is what one usually looks for.
  String _selected() {
    final TextEditingValue(:selection, :text) = widget.text.value;
    if (!selection.isValid || selection.isCollapsed) return '';
    final selected = selection.textInside(text);
    return isValidMobileWorkspaceTextQuery(selected) ? selected : '';
  }

  @override
  void initState() {
    super.initState();
    widget.text.addListener(_edited);
    if (_query.text.isEmpty) return;
    _search();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.text.showMatches(_hits, _current);
    });
  }

  @override
  void didUpdateWidget(DocumentFindBar old) {
    super.didUpdateWidget(old);
    if (widget.replace) _replace = true;
  }

  @override
  void dispose() {
    widget.text.removeListener(_edited);
    _query.dispose();
    _replacement.dispose();
    super.dispose();
  }

  void _edited() {
    if (_searched == widget.text.text) return;
    setState(_search);
    widget.text.showMatches(_hits, _current);
  }

  void _search() {
    _searched = widget.text.text;
    _hits = searchMobileWorkspaceText(
      _searched,
      _query.text,
      caseSensitive: _matchCase,
    ).hits;
    final selection = widget.text.selection;
    final from = selection.isValid ? selection.start : 0;
    final next = _hits.indexWhere((hit) => hit.start >= from);
    _current = _hits.isEmpty
        ? -1
        : next < 0
        ? 0
        : next;
  }

  void _find() {
    setState(_search);
    _show();
  }

  void _show() {
    widget.text.showMatches(_hits, _current);
    if (_current < 0) return;
    final hit = _hits[_current];
    widget.text.selection = TextSelection(
      baseOffset: hit.start,
      extentOffset: hit.end,
    );
    widget.onReveal();
  }

  void _step(int by) {
    if (_hits.isEmpty) return;
    setState(() => _current = (_current + by) % _hits.length);
    _show();
  }

  void _replaceWith({required bool all}) {
    if (_current < 0) return;
    try {
      final result = replaceMobileWorkspaceText(
        widget.text.text,
        _query.text,
        _replacement.text,
        caseSensitive: _matchCase,
        matchIndex: all ? null : _current,
      );
      widget.text.value = TextEditingValue(
        text: result.text,
        selection: .collapsed(offset: result.caretOffset),
      );
      if (!all) _show();
    } on FormatException catch (error) {
      showError(context, error.message);
    }
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {
      const SingleActivator(LogicalKeyboardKey.escape): widget.onClose,
      const SingleActivator(LogicalKeyboardKey.enter): () => _step(1),
      const SingleActivator(LogicalKeyboardKey.enter, shift: true): () =>
          _step(-1),
    },
    child: Material(
      color: AleraTokens.surfaceElevated,
      shape: RoundedRectangleBorder(
        borderRadius: .circular(AleraTokens.radiusLg),
        side: const BorderSide(color: AleraTokens.border),
      ),
      child: Container(
        width: _width,
        padding: const EdgeInsets.all(AleraTokens.space6),
        child: Column(
          mainAxisSize: .min,
          spacing: AleraTokens.space6,
          children: [
            Row(
              spacing: AleraTokens.space2,
              children: [
                _button(
                  _replace ? 'Hide Replace' : 'Show Replace',
                  _replace ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  () => setState(() => _replace = !_replace),
                ),
                Expanded(
                  child: DenseField(
                    controller: _query,
                    hintText: 'Find',
                    focusNode: widget.focusNode,
                    escapeClears: false,
                    onChanged: (_) => _find(),
                  ),
                ),
                ConstrainedBox(
                  constraints: const BoxConstraints(
                    minWidth: AleraTokens.space48,
                  ),
                  child: Text(
                    _query.text.isEmpty
                        ? ''
                        : _hits.isEmpty
                        ? context.tr('No results')
                        : '${_current + 1}/${_hits.length}',
                    textAlign: .center,
                    style: Theme.of(context).textTheme.labelSmall,
                  ),
                ),
                _button('Match Case', LucideIcons.caseSensitive, () {
                  _matchCase = !_matchCase;
                  _find();
                }, selected: _matchCase),
                _button(
                  'Previous Match',
                  LucideIcons.arrowUp,
                  _hits.isEmpty ? null : () => _step(-1),
                ),
                _button(
                  'Next Match',
                  LucideIcons.arrowDown,
                  _hits.isEmpty ? null : () => _step(1),
                ),
                _button('Close Search', LucideIcons.x, widget.onClose),
              ],
            ),
            if (_replace)
              Row(
                spacing: AleraTokens.space2,
                children: [
                  const SizedBox(width: AleraWebTokens.stripButtonSize),
                  Expanded(
                    child: DenseField(
                      controller: _replacement,
                      hintText: 'Replace',
                      icon: LucideIcons.replace,
                      escapeClears: false,
                      onChanged: (_) {},
                    ),
                  ),
                  _button(
                    'Replace',
                    LucideIcons.replace,
                    _hits.isEmpty ? null : () => _replaceWith(all: false),
                  ),
                  _button(
                    'Replace All',
                    LucideIcons.replaceAll,
                    _hits.isEmpty ? null : () => _replaceWith(all: true),
                  ),
                ],
              ),
          ],
        ),
      ),
    ),
  );

  Widget _button(
    String tooltip,
    IconData icon,
    VoidCallback? onPressed, {
    bool selected = false,
  }) => IconAction(
    tooltip: tooltip,
    icon: icon,
    selected: selected,
    size: AleraWebTokens.stripButtonSize,
    iconSize: AleraWebTokens.iconMd,
    onPressed: onPressed,
  );
}
