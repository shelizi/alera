import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/configuration_sync/presentation/lead_settings_review_view.dart';
import 'package:alera/src/features/configuration_sync/application/lead_settings_sync_controller.dart';
import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Kept apart from the other preferences: a server or a Host that is too old
/// for it must not take those away.
class const LeadSettingsSyncSection({
  super.key,
  required final String accountId,
  required final String origin,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final request = leadSettingsRequestProvider(
      accountId: accountId,
      origin: origin,
    );
    return Column(
      crossAxisAlignment: .stretch,
      spacing: AleraTokens.space12,
      children: [
        Text(
          context.tr('Lead And Group Chat'),
          style: Theme.of(context).textTheme.titleMedium,
        ),
        ref
            .watch(request)
            .when(
              loading: () => const LinearProgressIndicator(),
              error: (error, _) =>
                  _failed(context, error, () => ref.invalidate(request)),
              data: (request) => request == null
                  ? Text(
                      context.tr(
                        'Update the Runtime Host to synchronize the lead settings. Everything else is still synchronized.',
                      ),
                    )
                  : _review(context, ref, request),
            ),
      ],
    );
  }

  Widget _failed(BuildContext context, Object error, VoidCallback retry) =>
      Column(
        crossAxisAlignment: .start,
        children: [
          Text(context.tr(leadSettingsProblem(error))),
          TextButton(onPressed: retry, child: Text(context.tr('Retry'))),
        ],
      );

  Widget _review(
    BuildContext context,
    WidgetRef ref,
    LeadSettingsRequest request,
  ) {
    final provider = leadSettingsSyncControllerProvider(request);
    return ref
        .watch(provider)
        .when(
          loading: () => const LinearProgressIndicator(),
          error: (error, _) =>
              _failed(context, error, () => ref.invalidate(provider)),
          data: (state) {
            final controller = ref.read(provider.notifier);
            return LeadSettingsReviewView(
              state: state,
              onRefresh: controller.refresh,
              onHistory: controller.loadHistory,
              onRestore: (revision) => controller.refresh(revision: revision),
              onRetry: controller.retry,
              onChoice: controller.choose,
              onConfirm: (id, confirmed) =>
                  controller.confirm(id, confirmed: confirmed),
              onEditPurpose: controller.edit,
              onCheckPurpose: controller.check,
              onSharePurpose: (share) => controller.share(share: share),
              onApply: (upload) => controller.apply(upload: upload),
            );
          },
        );
  }
}
