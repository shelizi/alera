import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/content_search_results.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Finds text in all files of the workspace.
class const ContentSearchPanel({
  super.key,
  required final String runtimeId,
  required final String workspaceId,

  /// Whether it is the panel on view, which puts the cursor in its field.
  required final bool shown,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends StatefulWidget {
  @override
  State<ContentSearchPanel> createState() => _ContentSearchPanelState();
}

class _ContentSearchPanelState extends State<ContentSearchPanel> {
  static const _typingPause = Duration(milliseconds: 250);

  final _search = TextEditingController();
  final _focus = FocusNode();
  Timer? _typing;
  String _query = '';
  bool _matchCase = false;

  @override
  void initState() {
    super.initState();
    _focusField();
  }

  @override
  void didUpdateWidget(ContentSearchPanel old) {
    super.didUpdateWidget(old);
    if (widget.shown && !old.shown) _focusField();
  }

  /// Autofocus would leave the focus in the terminal.
  void _focusField() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) _focus.requestFocus();
  });

  @override
  void dispose() {
    _typing?.cancel();
    _search.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _searchLater(String text) {
    _typing?.cancel();
    _typing = Timer(_typingPause, () => setState(() => _query = text.trim()));
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: [
      Padding(
        padding: const EdgeInsets.all(AleraTokens.space8),
        child: Row(
          spacing: AleraTokens.space4,
          children: [
            Expanded(
              child: TextField(
                controller: _search,
                focusNode: _focus,
                onChanged: _searchLater,
                decoration: InputDecoration(
                  hintText: context.tr('Find in files'),
                ),
              ),
            ),
            IconAction(
              tooltip: 'Match Case',
              icon: LucideIcons.caseSensitive,
              selected: _matchCase,
              onPressed: () => setState(() => _matchCase = !_matchCase),
            ),
          ],
        ),
      ),
      const Divider(height: 1, color: AleraTokens.borderSubtle),
      Expanded(
        child: _query.isEmpty
            ? AleraEmptyState(
                icon: LucideIcons.search,
                message: context.tr(
                  'Search the text of all files in this workspace.',
                ),
              )
            : ContentSearchResults(
                runtimeId: widget.runtimeId,
                workspaceId: widget.workspaceId,
                query: _query,
                caseSensitive: _matchCase,
                onOpen: widget.onOpen,
              ),
      ),
    ],
  );
}
