import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// On-demand archive pages are kept separate from the frequently refreshed
/// recent receipts. Unmounting on scope or policy change discards every page.
class ManagementReceiptArchive extends StatefulWidget {
  const ManagementReceiptArchive({
    super.key,
    required this.client,
    required this.sessionId,
  });
  final ManagementAgentClient client;
  final String sessionId;
  @override
  State<ManagementReceiptArchive> createState() =>
      _ManagementReceiptArchiveState();
}

class _ManagementReceiptArchiveState extends State<ManagementReceiptArchive> {
  final _query = TextEditingController();
  ManagementJson? _page;
  final List<String?> _back = [];
  String? _before;
  bool _busy = false;
  bool _searching = false;
  String? _error;
  static final _uuid = RegExp(
    r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
  );
  @override
  void initState() {
    super.initState();
    unawaited(_load(reset: true));
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _load({
    String? before,
    String? action,
    bool reset = false,
    bool goBack = false,
  }) async {
    if (_busy) return;
    if (action != null && !_uuid.hasMatch(action)) {
      setState(() => _error = 'Enter a complete Action ID.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final page = await widget.client.actionReceipts(
        widget.sessionId,
        beforeActionId: before,
        actionId: action,
      );
      if (!mounted) return;
      final items = managementItems(page['items']);
      if (page['managementSessionId'] != widget.sessionId ||
          items.length > 16 ||
          items.any(
            (r) =>
                r['actionId'] is! String ||
                !_uuid.hasMatch(r['actionId'] as String),
          ) ||
          items.map((r) => r['actionId']).toSet().length != items.length ||
          (action != null &&
              (items.length > 1 ||
                  items.any((r) => r['actionId'] != action))) ||
          (page['hasOlder'] == true &&
              (items.isEmpty ||
                  page['nextBeforeActionId'] != items.last['actionId'] ||
                  page['nextBeforeActionId'] == before))) {
        throw const FormatException('Invalid receipt archive');
      }
      setState(() {
        if (reset || action != null || page['cursorExpired'] == true) {
          _back.clear();
        } else if (goBack) {
          if (_back.isNotEmpty) _back.removeLast();
        } else if (before != null) {
          _back.add(_before);
        }
        _before = before;
        _searching = action != null;
        _page = page;
      });
    } catch (_) {
      if (mounted)
        setState(
          () => _error =
              'Could not read saved receipts. Refresh history to retry.',
        );
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final items = managementItems(_page?['items']);
    final next = _page?['nextBeforeActionId'] as String?;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_page == null && !_busy)
          OutlinedButton(
            onPressed: () => unawaited(_load(reset: true)),
            child: const ManagementText('Newest'),
          )
        else if (_page != null) ...[
          TextField(
            controller: _query,
            decoration: InputDecoration(
              labelText: managementText(context, 'Action ID'),
              suffixIcon: IconButton(
                tooltip: managementText(context, 'Find exact receipt'),
                icon: const Icon(Icons.search),
                onPressed: _busy
                    ? null
                    : () => unawaited(
                        _load(action: _query.text.trim(), reset: true),
                      ),
              ),
            ),
            onSubmitted: (text) =>
                unawaited(_load(action: text.trim(), reset: true)),
          ),
          Wrap(
            spacing: 4,
            children: [
              TextButton(
                onPressed: _busy ? null : () => unawaited(_load(reset: true)),
                child: const ManagementText('Newest'),
              ),
              TextButton(
                onPressed: _busy || _searching || _back.isEmpty
                    ? null
                    : () => unawaited(_load(before: _back.last, goBack: true)),
                child: const ManagementText('Newer'),
              ),
              TextButton(
                onPressed:
                    _busy ||
                        _searching ||
                        _page?['hasOlder'] != true ||
                        next == null
                    ? null
                    : () => unawaited(_load(before: next)),
                child: const ManagementText('Older'),
              ),
            ],
          ),
          if (_page?['cursorExpired'] == true)
            const ManagementText(
              'Older records were pruned. Select Newest to reload.',
            )
          else if (items.isEmpty)
            const ManagementText('No saved receipt found in this session.'),
          for (final receipt in items)
            ListTile(
              dense: true,
              title: Text(
                "${managementText(context, receipt['actionKind']?.toString() ?? '')} · ${managementText(context, receipt['status']?.toString() ?? '')}",
              ),
              subtitle: SelectableText(
                [
                  receipt['actionId'],
                  receipt['createdAt'],
                  receipt['note'],
                  if (receipt['taskStatus'] is String)
                    managementText(
                      context,
                      'Native turn: {status} (success not verified)',
                      {
                        'status': managementText(
                          context,
                          receipt['taskStatus'].toString(),
                        ),
                      },
                    ),
                ].whereType<String>().join('\n'),
              ),
            ),
        ],
        if (_busy) const LinearProgressIndicator(),
        if (_error != null) ManagementText(_error!),
      ],
    );
  }
}
