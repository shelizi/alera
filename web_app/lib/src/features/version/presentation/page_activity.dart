import 'package:alera_web/src/features/workbench/presentation/document_text_controller.dart';
import 'package:flutter/material.dart';

/// Knows whether a dialog, menu or sheet is open.
class OpenDialogs extends NavigatorObserver {
  final _routes = <Route<Object?>>{};

  bool get any => _routes.isNotEmpty;

  /// Whether one of them holds text, which nothing brings back.
  bool get typed => _routes.any(
    (route) =>
        route is ModalRoute<Object?> &&
        hasTypedText(route.subtreeContext as Element?),
  );

  @override
  void didPush(Route<Object?> route, Route<Object?>? previousRoute) =>
      _add(route);

  @override
  void didPop(Route<Object?> route, Route<Object?>? previousRoute) =>
      _routes.remove(route);

  @override
  void didRemove(Route<Object?> route, Route<Object?>? previousRoute) =>
      _routes.remove(route);

  @override
  void didReplace({Route<Object?>? newRoute, Route<Object?>? oldRoute}) {
    _routes.remove(oldRoute);
    if (newRoute != null) _add(newRoute);
  }

  void _add(Route<Object?> route) {
    if (route is PopupRoute) _routes.add(route);
  }
}

/// Whether any text field under [root], or of the whole page, holds text. The
/// document editor is left out: it shows whole files, and its unsaved edits are
/// counted on their own.
bool hasTypedText([Element? root]) {
  var typed = false;
  void visit(Element element) {
    if (typed) return;
    if (element.widget case final EditableText field
        when !field.readOnly &&
            field.controller is! DocumentTextController &&
            field.controller.text.isNotEmpty) {
      typed = true;
      return;
    }
    element.visitChildren(visit);
  }

  (root ?? WidgetsBinding.instance.rootElement)?.visitChildren(visit);
  return typed;
}
