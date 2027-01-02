import 'dart:async';

import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Several open questions are answered one after another in one place. Only the
/// display joins them: each stays its own question with its own buttons.
class ManagementRoomQuestionChain {
  /// In the order they came while one was shown, the settled ones too.
  final List<String> ids = [];
  String? current;
  bool _waited = false;

  /// How often it went on by itself.
  int advances = 0;

  /// Shows [id], or closes the card when it is shown already.
  void toggle(String id, List<String> waiting) {
    if (current == id) return close();
    if (current == null) ids.clear();
    _add(waiting);
    current = id;
    _waited = true;
  }

  void close() {
    current = null;
    ids.clear();
  }

  void show(String id, List<String> waiting) {
    current = id;
    _waited = waiting.contains(id);
  }

  /// True when it went on to another question by itself. New questions join at
  /// the end and leave the shown one alone.
  bool update(List<String> waiting) {
    final shown = current;
    if (shown == null) return false;
    _add(waiting);
    // One that was looked back at stays.
    if (!_waited || waiting.contains(shown)) {
      _waited = waiting.contains(shown);
      return false;
    }
    final at = ids.indexOf(shown);
    final next = [
      ...ids.skip(at + 1),
      ...ids.take(at),
    ].where(waiting.contains).firstOrNull;
    if (next == null) {
      close();
      return false;
    }
    current = next;
    advances++;
    return true;
  }

  void _add(List<String> waiting) {
    for (final id in waiting) {
      if (!ids.contains(id)) ids.add(id);
    }
  }
}

/// The shown card with which of how many it is. Right after it changed by
/// itself it takes no press, so a second click meant for the card before does
/// not answer this one.
class ManagementRoomChainCard extends StatefulWidget {
  const ManagementRoomChainCard({
    super.key,
    required this.ids,
    required this.current,
    required this.onShow,
    required this.child,
    this.advances = 0,
    this.touch = false,
  });
  static const hold = Duration(milliseconds: 600);

  final List<String> ids;
  final String current;
  final ValueChanged<String> onShow;
  final Widget child;

  /// [ManagementRoomQuestionChain.advances], which tells a card that came by
  /// itself from one the user picked.
  final int advances;
  final bool touch;

  @override
  State<ManagementRoomChainCard> createState() =>
      _ManagementRoomChainCardState();
}

class _ManagementRoomChainCardState extends State<ManagementRoomChainCard> {
  Timer? _timer;

  /// Set when the card went on because the one before was settled.
  bool _held = false;

  @override
  void didUpdateWidget(ManagementRoomChainCard old) {
    super.didUpdateWidget(old);
    if (old.current == widget.current) return;
    _timer?.cancel();
    _held = old.advances != widget.advances;
    if (_held) {
      _timer = Timer(ManagementRoomChainCard.hold, () {
        if (mounted) setState(() => _held = false);
      });
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final at = widget.ids.indexOf(widget.current);
    final size = widget.touch ? 44.0 : 28.0;
    Widget arrow(String key, String label, IconData icon, int to) => IconButton(
      key: Key(key),
      tooltip: managementText(context, label),
      constraints: BoxConstraints(minWidth: size, minHeight: size),
      padding: EdgeInsets.zero,
      iconSize: 18,
      onPressed: to < 0 || to >= widget.ids.length
          ? null
          : () => widget.onShow(widget.ids[to]),
      icon: Icon(icon),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.ids.length > 1)
          Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              arrow(
                'management-waiting-previous',
                'Previous Question',
                Icons.chevron_left,
                at - 1,
              ),
              ManagementText(
                'Question {number} of {total}',
                values: {'number': at + 1, 'total': widget.ids.length},
                style: Theme.of(context).textTheme.labelMedium,
              ),
              arrow(
                'management-waiting-next',
                'Next Question',
                Icons.chevron_right,
                at + 1,
              ),
            ],
          ),
        AbsorbPointer(
          absorbing: _held,
          // A card of its own for each question, so nothing carries over.
          child: KeyedSubtree(
            key: ValueKey(widget.current),
            child: widget.child,
          ),
        ),
      ],
    );
  }
}
