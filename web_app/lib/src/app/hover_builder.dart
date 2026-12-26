import 'package:flutter/material.dart';

/// Rebuilds [builder] when the mouse enters or leaves.
class const HoverBuilder({
  super.key,
  required final Widget Function(BuildContext context, bool hovered) builder,
}) extends StatefulWidget {
  @override
  State<HoverBuilder> createState() => _HoverBuilderState();
}

class _HoverBuilderState extends State<HoverBuilder> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: widget.builder(context, _hovered),
  );
}
