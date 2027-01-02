import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/surfaces/alera_panel.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:flutter/material.dart';

/// A section that is closed until asked for, with its state beside the title.
class const ExternalFold({
  super.key,
  required final String id,
  required final String title,
  required final bool open,
  required final VoidCallback onToggle,
  final String? badge,
  final List<Widget> details = const <Widget>[],
  final List<Widget> children = const <Widget>[],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AleraPanel(
    children: <Widget>[
      ExternalRow(
        title: context.tr(title),
        details: details,
        controls: <Widget>[
          if (badge case final badge?) AleraBadge(label: context.tr(badge)),
          TextButton(
            key: ValueKey('external-$id-toggle'),
            onPressed: onToggle,
            child: Text(context.tr(open ? 'Collapse' : 'Expand')),
          ),
        ],
      ),
      if (open) ...children,
    ],
  );
}
