import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:flutter/material.dart';

typedef ManualSidebarItem = ({String id, String name, String subtitle});

/// Dedicated order editor avoids conflicting with the sidebar's swipe and
/// selection gestures. Only stable IDs are persisted, not workspace metadata.
class ManualSidebarOrderScreen extends StatefulWidget {
  const ManualSidebarOrderScreen({
    super.key,
    required this.title,
    required this.items,
    required this.onSave,
  });

  final String title;
  final List<ManualSidebarItem> items;
  final Future<void> Function(List<String>) onSave;

  @override
  State<ManualSidebarOrderScreen> createState() =>
      _ManualSidebarOrderScreenState();
}

class _ManualSidebarOrderScreenState extends State<ManualSidebarOrderScreen> {
  late final List<ManualSidebarItem> _items = List.of(widget.items);
  bool _saving = false;
  bool _failed = false;

  bool get _changed =>
      Iterable<int>.generate(_items.length)
          .any((i) => _items[i].id != widget.items[i].id);

  void _move(int oldIndex, int newIndex) {
    if (_saving ||
        newIndex < 0 ||
        newIndex >= _items.length ||
        oldIndex == newIndex) {
      return;
    }
    setState(() {
      _items.insert(newIndex, _items.removeAt(oldIndex));
    });
  }

  Future<void> _save() async {
    if (_saving || _failed || !_changed) return;
    setState(() {
      _saving = true;
      _failed = false;
    });
    try {
      await widget.onSave(
        _items.map((item) => item.id).toList(growable: false),
      );
      if (!mounted) return;
      setState(() => _saving = false);
      Navigator.of(context).pop();
    } on Object {
      if (mounted) {
        setState(() {
          _saving = false;
          _failed = true;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !_saving,
    child: Scaffold(
      appBar: AppBar(
        title: MobileText(widget.title),
        actions: [
          TextButton(
            onPressed: _saving || _failed || !_changed ? null : _save,
            child: const MobileText('Save'),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            if (_saving) const LinearProgressIndicator(),
            if (_failed)
              const Padding(
                padding: EdgeInsets.all(12),
                child: MobileText(
                  'Order not confirmed. Reopen the editor to load the latest Host order.',
                ),
              ),
            const Padding(
              padding: EdgeInsets.all(12),
              child: MobileText(
                'Drag handles or use the arrows to reorder. Existing project, section and parent relationships stay unchanged.',
              ),
            ),
            Expanded(
              child: ReorderableListView.builder(
                buildDefaultDragHandles: false,
                itemCount: _items.length,
                onReorderItem: _move,
                itemBuilder: (context, index) {
                  final item = _items[index];
                  return ListTile(
                    key: ValueKey(item.id),
                    title: Text(
                      item.name,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                    ),
                    subtitle: Text(
                      item.subtitle,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    leading: Text('${index + 1}'),
                    trailing: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        IconButton(
                          tooltip: mobileText(context, 'Move {name} up', {
                            'name': item.name,
                          }),
                          onPressed: _saving || index == 0
                              ? null
                              : () => _move(index, index - 1),
                          icon: const Icon(Icons.keyboard_arrow_up),
                        ),
                        IconButton(
                          tooltip: mobileText(context, 'Move {name} down', {
                            'name': item.name,
                          }),
                          onPressed: _saving || index == _items.length - 1
                              ? null
                              : () => _move(index, index + 1),
                          icon: const Icon(Icons.keyboard_arrow_down),
                        ),
                        if (!_saving)
                          ReorderableDragStartListener(
                            index: index,
                            child: const Padding(
                              padding: EdgeInsets.symmetric(
                                vertical: 12,
                                horizontal: 4,
                              ),
                              child: Icon(Icons.drag_handle),
                            ),
                          ),
                      ],
                    ),
                  );
                },
              ),
            ),
          ],
        ),
      ),
    ),
  );
}
