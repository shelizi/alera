import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_draft.dart';
import 'package:flutter/material.dart';

/// Returning a history entry only edits the draft; this screen has no PTY
/// client or write callback.
class TerminalComposeHistoryScreen extends StatefulWidget {
  const TerminalComposeHistoryScreen({super.key, required this.draft});
  final TerminalComposeDraft draft;
  @override
  State<TerminalComposeHistoryScreen> createState() =>
      _TerminalComposeHistoryScreenState();
}

class _TerminalComposeHistoryScreenState
    extends State<TerminalComposeHistoryScreen> {
  final _filter = TextEditingController();

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  Future<void> _clear() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Clear sent history?'),
        content: const MobileText(
          'This removes local history for this tab. It does not change terminal output or shell history.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const MobileText('Clear'),
          ),
        ],
      ),
    );
    if (mounted && confirmed == true) widget.draft.clearHistory();
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.draft,
    builder: (context, _) {
      final history = widget.draft.history;
      final query = _filter.text.trim().toLowerCase();
      final visible = history
          .where((entry) => entry.toLowerCase().contains(query))
          .toList();
      return Scaffold(
        appBar: AppBar(
          title: const MobileText('Sent history'),
          actions: [
            IconButton(
              tooltip: mobileText(context, 'Clear sent history'),
              icon: const Icon(Icons.delete_sweep_outlined),
              onPressed: history.isEmpty ? null : _clear,
            ),
          ],
        ),
        body: SafeArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
                child: TextField(
                  controller: _filter,
                  textInputAction: TextInputAction.search,
                  onChanged: (_) => setState(() {}),
                  decoration: InputDecoration(
                    hintText: mobileText(context, 'Filter sent inputs'),
                    prefixIcon: const Icon(Icons.search),
                    suffixIcon: _filter.text.isEmpty
                        ? null
                        : IconButton(
                            tooltip: mobileText(
                              context,
                              'Clear history filter',
                            ),
                            icon: const Icon(Icons.close),
                            onPressed: () => setState(_filter.clear),
                          ),
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                child: MobileText(
                  'This tab only · in memory · accepted inputs with Enter. Tap to edit, not execute. Inputs may contain secrets.',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              const Divider(height: 1),
              Expanded(
                child: visible.isEmpty
                    ? Center(
                        child: Text(
                          history.isEmpty
                              ? 'No confirmed sent inputs'
                              : 'No matching inputs',
                        ),
                      )
                    : ListView.builder(
                        keyboardDismissBehavior:
                            ScrollViewKeyboardDismissBehavior.onDrag,
                        itemCount: visible.length,
                        itemBuilder: (context, index) {
                          final entry = visible[index];
                          return ListTile(
                            title: Text(
                              entry,
                              maxLines: 4,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(fontFamily: 'monospace'),
                            ),
                            subtitle: MobileText(
                              '{count} characters',
                              values: {'count': entry.length},
                            ),
                            onTap: () => Navigator.pop(context, entry),
                            trailing: IconButton(
                              tooltip: mobileText(
                                context,
                                'Remove history entry',
                              ),
                              icon: const Icon(Icons.close),
                              onPressed: () =>
                                  widget.draft.removeHistory(entry),
                            ),
                          );
                        },
                      ),
              ),
            ],
          ),
        ),
      );
    },
  );
}
