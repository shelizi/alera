import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/version/domain/web_build.dart';
import 'package:alera_web/src/features/version/infra/served_build_time.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Which build of this page is open, whether the server has another one, and
/// the version of the connected Host.
class const VersionInfo({
  super.key,
  required final String runtimeId,

  /// [WebBuild.current] when null.
  final WebBuild? page,
  final Future<DateTime?> Function() readServed = readServedBuildTime,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final page = this.page ?? WebBuild.current;
    final connection = ref.watch(hostConnectionProvider(runtimeId));
    final client = connection.hasError ? null : connection.value;
    final unknown = context.tr('Unknown');
    return Column(
      crossAxisAlignment: .stretch,
      spacing: AleraTokens.space8,
      children: [
        VersionRow(
          'Web App Version',
          page.version ?? context.tr('Development Version'),
        ),
        VersionRow('Commit', page.shortCommit ?? unknown),
        VersionRow('Build Time', switch (page.builtAt) {
          final time? => dateTimeText(context, time.toLocal()),
          null => unknown,
        }),
        HostVersionRow(client: client),
        if (page.builtAt != null)
          _Answer(
            read: readServed,
            builder: (served, {required answered}) =>
                switch (page.isSameAs(served)) {
                  null => const SizedBox.shrink(),
                  true => const Tr(
                    'This page is the version on the server.',
                    style: TextStyle(color: AleraTokens.foregroundMuted),
                  ),
                  // Only told: a reload could lose what is being typed.
                  false => Tr(
                    'The server has another version of this page, built {time}. Reload the page to use it.',
                    values: {'time': dateTimeText(context, served!.toLocal())},
                    style: const TextStyle(color: AleraTokens.warning),
                  ),
                },
          ),
      ],
    );
  }
}

/// The version of the Host behind [client], or that nobody knows it.
class const HostVersionRow({
  super.key,
  required final MobileRuntimeClient? client,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final unknown = context.tr('Unknown');
    final client = this.client;
    if (client == null) return VersionRow('Host Version', unknown);
    return _Answer(
      // Another connection may lead to a Host that was updated.
      key: ObjectKey(client),
      read: () => _hostVersion(client),
      builder: (version, {required answered}) =>
          VersionRow('Host Version', answered ? version ?? unknown : '…'),
    );
  }
}

Future<String?> _hostVersion(MobileRuntimeClient client) async {
  final status = await client.requestMap('status.get');
  return switch (status['runtimeHostVersion']) {
    final String version when version.trim().isNotEmpty => version.trim(),
    _ => null,
  };
}

/// Side by side, or below each other where that does not fit.
class const VersionRow(final String label, final String value, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Wrap(
    alignment: .spaceBetween,
    spacing: AleraTokens.space16,
    children: [
      Tr(label),
      Text(value, style: const TextStyle(color: AleraTokens.foregroundMuted)),
    ],
  );
}

/// Asks once. No answer and a failure are the same here: nothing is claimed.
class const _Answer<T extends Object>({
  super.key,
  required final Future<T?> Function() read,
  required final Widget Function(T? value, {required bool answered}) builder,
}) extends StatefulWidget {
  @override
  State<_Answer<T>> createState() => _AnswerState<T>();
}

class _AnswerState<T extends Object> extends State<_Answer<T>> {
  late final Future<T?> _answer = widget.read();

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _answer,
    builder: (_, snapshot) => widget.builder(
      snapshot.data,
      answered: snapshot.connectionState == .done,
    ),
  );
}
