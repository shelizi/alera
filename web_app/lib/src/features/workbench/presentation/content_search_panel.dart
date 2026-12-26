import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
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
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends StatefulWidget {
  @override
  State<ContentSearchPanel> createState() => ContentSearchPanelState();
}

class ContentSearchPanelState extends State<ContentSearchPanel> {
  static const _typingPause = Duration(milliseconds: 250);

  final _search = TextEditingController();
  final _focus = FocusNode();
  Timer? _typing;
  String _query = '';
  bool _matchCase = false;

  /// Puts the cursor in the search field.
  void focus() => _focus.requestFocus();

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
                autofocus: true,
                onChanged: _searchLater,
                decoration: const InputDecoration(hintText: 'Find in files'),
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
            ? const AleraEmptyState(
                icon: LucideIcons.search,
                message: 'Search the text of all files in this workspace.',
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
