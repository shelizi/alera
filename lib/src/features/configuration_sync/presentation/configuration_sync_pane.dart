import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/configuration/alera_configuration_review.dart';
import 'package:alera/src/features/configuration_sync/application/configuration_sync_controller.dart';
import 'package:alera/src/features/configuration_sync/presentation/lead_settings_sync_section.dart';
import 'package:alera_configuration/alera_configuration.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const ConfigurationSyncPane({super.key}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    return ref
        .watch(configurationSyncServiceProvider)
        .when(
          loading: () => const LinearProgressIndicator(),
          error: (e, _) => Text(e.toString()),
          data: (service) {
            final provider = configurationSyncControllerProvider(service);
            final preferences = ref
                .watch(provider)
                .when(
                  loading: () => const LinearProgressIndicator(),
                  error: (e, _) => Column(
                    children: [
                      Text(e.toString()),
                      TextButton(
                        onPressed: () => ref.invalidate(provider),
                        child: Text(context.tr('Retry')),
                      ),
                    ],
                  ),
                  data: (state) {
                    final controller = ref.read(provider.notifier);
                    return Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Text(
                          context.tr(
                            'Private preference sync: only supported display, editor and interaction preferences are shared. Commands, prompts, credentials and remote service settings stay local.',
                          ),
                        ),
                        const SizedBox(height: 12),
                        AleraConfigurationReview(
                          target: service.target.label,
                          state: state,
                          onRefresh: controller.refresh,
                          onHistory: controller.loadHistory,
                          onRestore: (revision) =>
                              controller.refresh(revision: revision),
                          onChoice: controller.choose,
                          onRename: controller.rename,
                          onChooseAll: controller.chooseAll,
                          onApply: (upload) => controller.apply(upload: upload),
                          onRetry: controller.retry,
                        ),
                      ],
                    );
                  },
                );
            final target = service.target;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                preferences,
                if ((target, service.privateOrigin) case (
                  RuntimeConfigurationTarget(:final accountId),
                  final String origin,
                )) ...[
                  const Divider(height: AleraTokens.space32),
                  LeadSettingsSyncSection(accountId: accountId, origin: origin),
                ],
              ],
            );
          },
        );
  }
}
