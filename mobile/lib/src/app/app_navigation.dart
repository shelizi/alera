import 'package:flutter/material.dart';

final GlobalKey<NavigatorState> aleraNavigatorKey = GlobalKey<NavigatorState>();

final aleraRouteObserver = AleraRouteObserver();

/// Tracks the visible route so an in-progress gesture cannot pop a newer route.
class AleraRouteObserver extends NavigatorObserver {
  Route<dynamic>? topRoute;

  @override
  void didChangeTop(Route<dynamic> topRoute, Route<dynamic>? previousTopRoute) {
    this.topRoute = topRoute;
  }
}
