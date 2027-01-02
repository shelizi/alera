import 'dart:async';
import 'dart:ui' show PlatformDispatcher;

import 'package:alera_mobile/src/app/lifecycle/app_lifecycle_controller.dart';
import 'package:alera_mobile/src/app/lifecycle/network_path_changes.dart';
import 'package:alera_mobile/src/app/localization/mobile_language_controller.dart';
import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/background_notices/application/awake_hold.dart';
import 'package:alera_mobile/src/features/background_notices/application/background_connections.dart';
import 'package:alera_mobile/src/features/background_notices/application/background_notice_providers.dart';
import 'package:alera_mobile/src/features/background_notices/application/host_notice_feed.dart';
import 'package:alera_mobile/src/features/background_notices/application/host_notice_link.dart';
import 'package:alera_mobile/src/features/background_notices/application/room_notice_presenter.dart';
import 'package:alera_mobile/src/features/background_notices/domain/background_notice_settings.dart';
import 'package:alera_mobile/src/features/background_notices/domain/background_notice_state.dart';
import 'package:alera_mobile/src/features/background_notices/infra/background_notice_store.dart';
import 'package:alera_mobile/src/features/background_notices/infra/notice_connection_service.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/push_notifications/application/pending_push_intent_controller.dart';
import 'package:alera_mobile/src/features/push_notifications/application/push_notification_providers.dart';
import 'package:alera_mobile/src/features/push_notifications/domain/push_navigation_intent.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_client_factory.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/widgets.dart' show AppLifecycleState, Locale;
import 'package:flutter_riverpod/flutter_riverpod.dart'
    show ProviderSubscription;
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'background_notices.g.dart';

/// Tells the user what happened in the group chats while the app is not in
/// front. It owns one [HostNoticeLink] per paired Host, only while the user
/// turned it on.
///
/// Something has to listen to it for as long as the app runs, also without a
/// screen. See `main.dart`.
@Riverpod(keepAlive: true)
class BackgroundNotices extends _$BackgroundNotices {
  final _log = Logger('BackgroundNotices');
  final _links = <String, ({PairedHostProfile host, HostNoticeLink link})>{};
  late NoticeConnectionService _service;
  late RoomNoticePresenter _presenter;
  late AwakeHold _awake;
  late BackgroundNoticeStore _store;
  late BackgroundConnections _connections;
  late Duration _delay;
  BackgroundNoticeSettings _settings = const BackgroundNoticeSettings();
  ProviderSubscription<AsyncValue<NetworkPathChange?>>? _network;
  Timer? _leaving;
  Timer? _describing;
  bool _publishing = false;

  static bool _isBackground(AppLifecycleState state) => switch (state) {
    .hidden || .paused || .detached => true,
    .resumed || .inactive => false,
  };

  bool get _inBackground =>
      _isBackground(ref.read(appLifecycleControllerProvider));

  @override
  Future<BackgroundNoticeState> build() async {
    _service = ref.watch(noticeConnectionServiceProvider);
    if (!_service.isSupported) return const BackgroundNoticeState();
    final rooms = ref.watch(roomsInViewProvider);
    _store = ref.watch(backgroundNoticeStoreProvider);
    _connections = ref.watch(backgroundConnectionsProvider);
    _delay = ref.watch(backgroundNoticeDelayProvider);
    _awake = AwakeHold(_service.hold);
    _presenter = RoomNoticePresenter(
      board: ref.watch(roomNoticeBoardProvider),
      settings: () => _settings,
      locale: _locale,
      isLocked: _service.isLocked,
      isSeen: (hostId) => !_inBackground && rooms.sees(hostId),
    );
    rooms.onSeen = (hostId) => unawaited(_presenter.clear(hostId));
    final subscriptions = [
      _service.looks.listen((_) => unawaited(_look())),
      _service.locks.listen(
        (locked) => unawaited(
          _presenter.lockChanged(locked).catchError(_note('lock change')),
        ),
      ),
      _service.screens.listen((_) => unawaited(_screenAttached())),
    ];
    ref
      ..onDispose(() {
        rooms.onSeen = null;
        for (final subscription in subscriptions) {
          unawaited(subscription.cancel());
        }
        _stop();
      })
      ..listen(appLifecycleControllerProvider, (before, now) {
        if (before == null || _isBackground(before) != _isBackground(now)) {
          _lifecycleChanged(now);
        }
      })
      ..listen(pairedHostsControllerProvider, (_, next) {
        if (next.value case final hosts? when !next.hasError) _follow(hosts);
      })
      ..listen(mobileLanguageControllerProvider, (_, _) => _describeSoon());
    await _initializeNotifications();
    _settings = await _store.settings();
    if (_settings.enabled) unawaited(_start());
    return BackgroundNoticeState(
      supported: true,
      settings: _settings,
      hosts: _statuses(),
    );
  }

  void Function(Object, StackTrace) _note(String what) =>
      (error, stackTrace) => _log.warning('$what failed', error, stackTrace);

  Locale _locale() => resolveMobileLocale(
    ref.read(mobileLanguageControllerProvider).value ?? .system,
    PlatformDispatcher.instance.locale,
  );

  /// The other notifications may have done this already, or never do it.
  Future<void> _initializeNotifications() async {
    try {
      await ref
          .read(mobileLocalNotificationServiceProvider)
          .initialize(onSelected: _select);
    } on Object catch (error, stackTrace) {
      _log.warning('notifications are not available', error, stackTrace);
    }
  }

  void _select(PushNavigationIntent intent) =>
      ref.read(pendingPushIntentControllerProvider.notifier).setIntent(intent);

  Future<void> _screenAttached() => ref
      .read(mobileLocalNotificationServiceProvider)
      .checkLaunch(onSelected: _select)
      .catchError(_note('reading the opened notification'));

  /// Turns it on, after the phone allowed notifications.
  Future<BackgroundNoticeStart> enable() async {
    await future;
    final board = ref.read(roomNoticeBoardProvider);
    if (!await board.requestPermission() && !await board.isPermitted()) {
      return .notPermitted;
    }
    await _describe();
    if (!await _service.enable()) {
      await _service.disable();
      return .failed;
    }
    await _save(_settings.copyWith(enabled: true));
    await _start(enabled: true);
    return .started;
  }

  Future<void> disable() async {
    await future;
    await _save(_settings.copyWith(enabled: false));
    final hosts = [..._links.keys];
    _stop();
    await _service.disable();
    // Turned on again later, it begins there and not with what was missed.
    for (final hostId in hosts) {
      await _store.saveTold(hostId, null);
    }
  }

  Future<void> choose(BackgroundNoticeSettings settings) async {
    await future;
    await _save(settings.copyWith(enabled: _settings.enabled));
  }

  Future<void> _save(BackgroundNoticeSettings settings) async {
    await _store.saveSettings(settings);
    _settings = settings;
    _publish();
  }

  Future<void> _start({bool enabled = false}) async {
    try {
      await ref.read(mobileLanguageControllerProvider.future);
    } on Object {
      // The language of the phone does as well.
    }
    try {
      final locale = _locale();
      await ref
          .read(roomNoticeBoardProvider)
          .name(
            channel: translateMobile(locale, 'Group Chat'),
            description: translateMobile(
              locale,
              'Finished work, questions and replies.',
            ),
          );
      // Also after a restart of the app that Android did not begin itself.
      if (!enabled && !await _service.enable()) {
        _log.warning('the background connection was not started');
      }
      final hosts = await ref.read(pairedHostsControllerProvider.future);
      if (!ref.mounted || !_settings.enabled) return;
      _network ??= ref.listen(networkPathChangesProvider, (_, next) {
        if (next.value?.available ?? false) unawaited(_look());
      });
      _follow(hosts);
    } on Object catch (error, stackTrace) {
      _log.warning('background notices did not start', error, stackTrace);
    }
    _describeSoon();
  }

  void _stop() {
    _leaving?.cancel();
    _describing?.cancel();
    _network?.close();
    _network = null;
    for (final hostId in [..._links.keys]) {
      _drop(hostId);
    }
  }

  void _drop(String hostId) {
    _connections.remove(hostId);
    unawaited(_links.remove(hostId)?.link.dispose());
  }

  void _follow(List<PairedHostProfile> hosts) {
    if (!_settings.enabled) return;
    // A Host without a pairing has no group chat for this phone.
    final paired = {
      for (final host in hosts)
        if (!host.isRemote) host.id: host,
    };
    for (final hostId in [..._links.keys]) {
      if (paired.containsKey(hostId)) continue;
      _drop(hostId);
      unawaited(_store.saveTold(hostId, null));
    }
    for (final host in paired.values) {
      final known = _links[host.id];
      if (known != null && known.host.runtimeId == host.runtimeId) {
        _links[host.id] = (host: host, link: known.link);
        continue;
      }
      if (known != null) _drop(host.id);
      final link = _link(host);
      _links[host.id] = (host: host, link: link);
      _connections.add(host.id, link.yieldToPages);
      link.start(background: _service.staysConnected && _inBackground);
    }
    _publish();
  }

  HostNoticeLink _link(PairedHostProfile host) => HostNoticeLink(
    hostId: host.id,
    feed: HostNoticeFeed(
      hostId: host.id,
      store: _store,
      receive: (page) => _presenter.receive(host.id, host.runtimeId, page),
      awake: _awake,
    ),
    shared: _PagesConnection(ref, host.id),
    open: (attempt) => HostConnectionClientFactory(
      ref: ref,
      hostId: host.id,
      directTimeout: const Duration(seconds: 8),
    ).openWithin(attempt),
    awake: _awake,
    changed: _publish,
  );

  void _lifecycleChanged(AppLifecycleState now) {
    _leaving?.cancel();
    // An iPhone cannot have a connection of its own in the background. What
    // came while the app was away is read when it returns, also when the
    // connection of the pages survived.
    if (!_service.staysConnected) {
      if (_isBackground(now)) return;
      for (final (host: _, :link) in _links.values) {
        unawaited(link.feed.read());
      }
      return;
    }
    if (_isBackground(now)) {
      _leaving = Timer(_delay, _toBackground);
      return;
    }
    for (final (host: _, :link) in _links.values) {
      link.toForeground();
    }
  }

  void _toBackground() {
    for (final (host: _, :link) in _links.values) {
      unawaited(link.toBackground());
    }
  }

  /// The phone woke up or has another network.
  Future<void> _look() async {
    if (!_service.staysConnected || !_inBackground) return;
    // A page may have taken the connection in the meantime.
    if (!(_leaving?.isActive ?? false)) _toBackground();
    await Future.wait([
      for (final (host: _, :link) in _links.values) link.look(),
    ]);
  }

  List<HostNotices> _statuses() => [
    for (final (:host, :link) in _links.values)
      (
        name: host.effectiveName,
        status: link.needsUpdate
            ? .needsUpdate
            : link.isConnected
            ? .connected
            : .waiting,
      ),
  ];

  /// Later, because a link may change while another provider is built.
  void _publish() {
    if (_publishing) return;
    _publishing = true;
    scheduleMicrotask(_publishNow);
  }

  void _publishNow() {
    _publishing = false;
    if (!ref.mounted) return;
    if (state.value case final current?) {
      state = AsyncData(
        current.copyWith(settings: _settings, hosts: _statuses()),
      );
    }
    _describeSoon();
  }

  /// The connection changes hands when the app is left, which is no news.
  void _describeSoon() {
    if (!_settings.enabled) return;
    _describing?.cancel();
    _describing = Timer(
      const Duration(seconds: 3),
      () => unawaited(_describe()),
    );
  }

  Future<void> _describe() {
    final locale = _locale();
    final (title, text) = _status(locale, _statuses());
    return _service.describe(
      channel: translateMobile(locale, 'Background Connection'),
      title: title,
      text: text,
    );
  }

  static (String, String) _status(Locale locale, List<HostNotices> hosts) {
    final connected = [
      for (final (:name, :status) in hosts)
        if (status == .connected) name,
    ];
    if (hosts.isEmpty) {
      return ('Alera', translateMobile(locale, 'No computer is paired.'));
    }
    if (connected.isEmpty) {
      return (
        translateMobile(locale, 'Not connected'),
        translateMobile(locale, 'Alera keeps trying to reach your computer.'),
      );
    }
    return (
      translateMobile(locale, 'Connected'),
      connected.length == hosts.length
          ? connected.join(', ')
          : translateMobile(locale, '{count} of {total} computers', {
              'count': connected.length,
              'total': hosts.length,
            }),
    );
  }
}

class _PagesConnection implements SharedHostConnection {
  _PagesConnection(this._ref, String hostId)
    : _provider = hostConnectionControllerProvider(hostId);

  final Ref _ref;
  final HostConnectionControllerProvider _provider;

  @override
  void Function() watch(void Function(MobileRuntimeClient? client) changed) {
    final subscription = _ref.listen(_provider, (_, next) {
      final client = next.isLoading || next.hasError ? null : next.value;
      changed(client != null && client.isConnectionUsable ? client : null);
    }, fireImmediately: true);
    return subscription.close;
  }

  @override
  bool get isBusy =>
      _ref.exists(_provider) &&
      (_ref.read(_provider).value?.hasPendingRequests ?? false);

  @override
  Future<void> release() async {
    if (_ref.exists(_provider)) {
      await _ref.read(_provider.notifier).releaseForBackground();
    }
  }
}
