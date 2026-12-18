import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_replace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_search.dart';
import 'package:flutter/material.dart';

/// Operates on the unsaved editor draft. It never calls the Host.
class MobileWorkspaceEditorFindBar extends StatefulWidget {
  const MobileWorkspaceEditorFindBar({
    super.key,
    required this.editor,
    required this.editorFocus,
    this.searchFocus,
    this.revealSelection,
    required this.enabled,
    required this.onClose,
  });

  final TextEditingController editor;
  final FocusNode editorFocus;
  final FocusNode? searchFocus;
  final VoidCallback? revealSelection;
  final bool enabled;
  final VoidCallback onClose;

  @override
  State<MobileWorkspaceEditorFindBar> createState() =>
      _MobileWorkspaceEditorFindBarState();
}

class _MobileWorkspaceEditorFindBarState
    extends State<MobileWorkspaceEditorFindBar> {
  final _query = TextEditingController();
  final _replacement = TextEditingController();
  late String _observedText;
  MobileWorkspaceTextSearchResult _result =
      const MobileWorkspaceTextSearchResult(hits: [], limited: false);
  bool _caseSensitive = false;
  bool _confirming = false;
  int _selected = 0;

  @override
  void initState() {
    super.initState();
    _observedText = widget.editor.text;
    widget.editor.addListener(_draftChanged);
  }

  @override
  void dispose() {
    widget.editor.removeListener(_draftChanged);
    _query.dispose();
    _replacement.dispose();
    super.dispose();
  }

  bool get _enabled => widget.enabled && !_confirming;
  bool get _hasHits => _result.hits.isNotEmpty;

  int get _anchor =>
      widget.editor.selection.isValid ? widget.editor.selection.start : 0;

  void _rebuildSearch(int anchor) {
    _observedText = widget.editor.text;
    _result = searchMobileWorkspaceText(
      _observedText,
      _query.text,
      caseSensitive: _caseSensitive,
    );
    final index = _result.hits.indexWhere((hit) => hit.start >= anchor);
    _selected = index < 0 ? 0 : index;
  }

  void _draftChanged() {
    if (!mounted || _observedText == widget.editor.text) return;
    setState(() => _rebuildSearch(_anchor));
  }

  void _select({required bool focusEditor}) {
    if (!_enabled || !_hasHits) return;
    final hit = _result.hits[_selected];
    if (focusEditor) widget.editorFocus.requestFocus();
    widget.editor.selection = TextSelection(
      baseOffset: hit.start,
      extentOffset: hit.end,
    );
    widget.revealSelection?.call();
  }

  void _queryChanged() {
    setState(() => _rebuildSearch(_anchor));
    _select(focusEditor: false);
  }

  void _move(int step) {
    if (!_enabled || !_hasHits) return;
    setState(() => _selected = (_selected + step) % _result.hits.length);
    _select(focusEditor: true);
  }

  void _showError(String message) {
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: MobileText(message)));
  }

  void _replaceCurrent() {
    if (!_enabled || !_hasHits) return;
    _replace(matchIndex: _selected);
  }

  void _replace({int? matchIndex}) {
    if (!_enabled) return;
    try {
      final plan = replaceMobileWorkspaceText(
        widget.editor.text,
        _query.text,
        _replacement.text,
        caseSensitive: _caseSensitive,
        matchIndex: matchIndex,
      );
      if (plan.count == 0) return;
      // One controller update, preserving all text outside the matches.
      // The editor still requires its normal SHA-256-protected Save action.
      widget.editor.value = TextEditingValue(
        text: plan.text,
        selection: TextSelection.collapsed(offset: plan.caretOffset),
      );
      setState(() => _rebuildSearch(plan.caretOffset));
      if (matchIndex != null) _select(focusEditor: false);
    } on FormatException catch (error) {
      _showError(error.message);
    }
  }

  Future<void> _replaceAll() async {
    if (!_enabled || !_hasHits || _result.limited) return;
    final draft = widget.editor.text;
    final query = _query.text;
    final replacement = _replacement.text;
    final caseSensitive = _caseSensitive;
    final count = _result.hits.length;
    setState(() => _confirming = true);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Replace all matches?'),
        content: MobileText(
          'Replace {count} matches in the current draft? The host file will not change until you save.',
          values: {'count': count},
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const MobileText('Replace all'),
          ),
        ],
      ),
    );
    if (!mounted) return;
    setState(() => _confirming = false);
    if (confirmed != true || !widget.enabled) return;
    if (draft != widget.editor.text ||
        query != _query.text ||
        replacement != _replacement.text ||
        caseSensitive != _caseSensitive) {
      _showError('The draft or search changed. Review the matches again.');
      return;
    }
    _replace();
  }

  String _count(BuildContext context) {
    if (_query.text.isEmpty) return mobileText(context, 'Enter text to find');
    if (!isValidMobileWorkspaceTextQuery(_query.text)) {
      return mobileText(context, 'Enter at most 256 code units on one line');
    }
    if (!_hasHits) return mobileText(context, 'No matches');
    final hit = _result.hits[_selected];
    return mobileText(context, '{index} / {total} · Line {line}', {
      'index': _selected + 1,
      'total': '${_result.hits.length}${_result.limited ? '+' : ''}',
      'line': hit.lineNumber,
    });
  }

  @override
  Widget build(BuildContext context) {
    return IgnorePointer(
      ignoring: !_enabled,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: AleraSearchField(
                  controller: _query,
                  focusNode: widget.searchFocus,
                  hintText: mobileText(context, 'Find in draft'),
                  autofocus: true,
                  dense: true,
                  onChanged: (_) => _queryChanged(),
                ),
              ),
              IconButton(
                tooltip: mobileText(context, 'Match case'),
                isSelected: _caseSensitive,
                icon: const Icon(Icons.text_fields),
                onPressed: !_enabled
                    ? null
                    : () {
                        _caseSensitive = !_caseSensitive;
                        _queryChanged();
                      },
              ),
              IconButton(
                tooltip: mobileText(context, 'Close find and replace'),
                icon: const Icon(Icons.close),
                onPressed: _enabled ? widget.onClose : null,
              ),
            ],
          ),
          Row(
            children: [
              Expanded(
                child: Text(
                  _count(context),
                  key: const ValueKey('editor-find-count'),
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              IconButton(
                tooltip: mobileText(context, 'Previous draft match'),
                icon: const Icon(Icons.keyboard_arrow_up),
                onPressed: _enabled && _hasHits ? () => _move(-1) : null,
              ),
              IconButton(
                tooltip: mobileText(context, 'Next draft match'),
                icon: const Icon(Icons.keyboard_arrow_down),
                onPressed: _enabled && _hasHits ? () => _move(1) : null,
              ),
            ],
          ),
          TextField(
            key: const ValueKey('editor-replacement'),
            controller: _replacement,
            enabled: _enabled,
            maxLines: 1,
            decoration: InputDecoration(
              isDense: true,
              labelText: mobileText(context, 'Replace with'),
              border: const OutlineInputBorder(),
            ),
          ),
          Wrap(
            alignment: WrapAlignment.end,
            children: [
              TextButton(
                onPressed: _enabled && _hasHits ? _replaceCurrent : null,
                child: const MobileText('Replace'),
              ),
              TextButton(
                onPressed: _enabled && _hasHits && !_result.limited
                    ? _replaceAll
                    : null,
                child: const MobileText('Replace all'),
              ),
            ],
          ),
          if (_result.limited)
            const MobileText(
              'More than 5,000 matches. Refine the search for Replace all.',
            ),
        ],
      ),
    );
  }
}
