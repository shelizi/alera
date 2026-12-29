import 'dart:async';

import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/localization/mobile_language_controller.dart';
import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_restorer.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:alera_mobile/src/app/edge_back_navigation.dart';
import 'package:alera_mobile/src/app/keyboard_swipe_dismiss.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/hosts/presentation/host_list_screen.dart';
import 'package:alera_mobile/src/features/push_notifications/application/pending_push_intent_controller.dart';
import 'package:alera_mobile/src/features/push_notifications/application/push_coordinator.dart';
import 'package:alera_mobile/src/features/push_notifications/domain/push_navigation_intent.dart';
import 'package:alera_mobile/src/features/push_notifications/presentation/push_intent_router.dart';
import 'package:alera_mobile/src/features/updater/presentation/mobile_update_prompt.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const AleraMobileApp({super.key}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AleraMobileApp> createState() => _AleraMobileAppState();
}

class _AleraMobileAppState extends ConsumerState<AleraMobileApp> {
  late final LastOpenedLocationCoordinator _locationCoordinator;

  @override
  void initState() {
    super.initState();
    _locationCoordinator = ref.read(lastOpenedLocationCoordinatorProvider);
    aleraRouteObserver.addRoutePopListener(_handleRoutePop);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      // A notification may have been opened before there was a screen.
      if (ref.read(pendingPushIntentControllerProvider) case final intent?) {
        _openIntent(intent);
        return;
      }
      unawaited(restoreLastOpenedLocation(ref, isMounted: () => mounted));
    });
  }

  @override
  void dispose() {
    aleraRouteObserver.removeRoutePopListener(_handleRoutePop);
    super.dispose();
  }

  void _openIntent(PushNavigationIntent intent) {
    _locationCoordinator.cancelRestore();
    ref.read(pendingPushIntentControllerProvider.notifier).clear();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      routePushIntent(ref, intent);
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  void _handleRoutePop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (route is PageRoute && previousRoute != null && previousRoute.isFirst) {
      _locationCoordinator.clear();
    }
  }

  @override
  Widget build(BuildContext context) {
    ref.watch(pushCoordinatorProvider);
    ref.listen(pendingPushIntentControllerProvider, (previous, next) {
      if (next != null) _openIntent(next);
    });
    final language =
        ref.watch(mobileLanguageControllerProvider).value ??
        MobileAppLanguage.system;
    return MaterialApp(
      locale: language.explicitLocale,
      supportedLocales: mobileSupportedLocales,
      localizationsDelegates: GlobalMaterialLocalizations.delegates,
      localeListResolutionCallback: (locales, _) =>
          resolveMobileLocale(language, locales?.firstOrNull),
      navigatorKey: aleraNavigatorKey,
      navigatorObservers: [aleraRouteObserver],
      builder: (context, child) => AleraEdgeBackNavigation(
        navigatorKey: aleraNavigatorKey,
        routeObserver: aleraRouteObserver,
        child: AleraKeyboardSwipeDismiss(child: child!),
      ),
      title: 'Alera',
      debugShowCheckedModeBanner: false,
      theme: buildAleraMobileDarkTheme(),
      // Wrapping the first route rather than `builder`, which mounts above the
      // Navigator and leaves the prompt without one to push a dialog onto.
      home: const MobileUpdatePrompt(child: HostListScreen()),
    );
  }
}
