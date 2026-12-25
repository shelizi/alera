import 'package:flutter/material.dart';

String dateTimeText(BuildContext context, DateTime time) {
  final text = MaterialLocalizations.of(context);
  return '${text.formatShortDate(time)} '
      '${text.formatTimeOfDay(.fromDateTime(time))}';
}
