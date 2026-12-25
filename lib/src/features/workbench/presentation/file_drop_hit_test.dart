import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

/// Whether [context] is what a person sees at [globalPosition].
///
/// The native drop plugin compares bounds only, so a target also hears about
/// files dropped on something that covers it, such as a Bot chat.
bool fileDropReaches(BuildContext context, Offset globalPosition) {
  final target = context.findRenderObject();
  if (target == null || !target.attached) return false;
  final hits = HitTestResult();
  WidgetsBinding.instance.hitTestInView(
    hits,
    globalPosition,
    View.of(context).viewId,
  );
  return hits.path.any((entry) => identical(entry.target, target));
}
