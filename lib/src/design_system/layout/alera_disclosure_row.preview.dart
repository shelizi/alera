import 'package:alera/src/design_system/alera_preview.dart';
import 'package:alera/src/design_system/layout/alera_disclosure_row.dart';
import 'package:alera/src/design_system/surfaces/alera_panel.dart';
import 'package:flutter/material.dart';

@AleraPreview(name: 'Closed', group: 'Disclosure row', size: Size(520, 160))
Widget aleraDisclosureRowPreview() => const SizedBox(
  width: 480,
  child: AleraPanel(
    children: <Widget>[
      AleraDisclosureRow(
        title: 'Codex',
        summary: '2 accounts · OK',
        trailing: <Widget>[Switch(value: true, onChanged: _ignoreValue)],
        children: <Widget>[Text('Account details')],
      ),
      AleraDisclosureRow(
        title: 'Devin',
        summary: '1 account · Used up',
        needsAttention: true,
        children: <Widget>[Text('Account details')],
      ),
    ],
  ),
);

void _ignoreValue(bool _) {}
