import 'package:flutter/material.dart';

final GlobalKey<NavigatorState> aleraNavigatorKey = GlobalKey<NavigatorState>();

final aleraRouteObserver = AleraRouteObserver();

typedef RoutePopCallback = void Function(
  Route<dynamic> route,
  Route<dynamic>? previousRoute,
);

/// Tracks the visible route so an in-progress gesture cannot pop a newer route.
class AleraRouteObserver extends NavigatorObserver {
  Route<dynamic>? topRoute;
  final Set<RoutePopCallback> _popListeners = <RoutePopCallback>{};

  void addRoutePopListener(RoutePopCallback listener) {
    _popListeners.add(listener);
  }

  void removeRoutePopListener(RoutePopCallback listener) {
    _popListeners.remove(listener);
  }

  @override
  void didChangeTop(Route<dynamic> topRoute, Route<dynamic>? previousTopRoute) {
    this.topRoute = topRoute;
  }

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    for (final listener in List<RoutePopCallback>.of(_popListeners)) {
      listener(route, previousRoute);
    }
  }
}
