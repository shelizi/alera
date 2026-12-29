import 'package:alera/src/design_system/alera_preview.dart';
import 'package:alera/src/features/configuration_sync/presentation/lead_settings_review_view.dart';
import 'package:alera/src/features/configuration_sync/domain/lead_settings_review.dart';
import 'package:flutter/material.dart';

@AleraPreview(name: 'Lead Settings Review', group: 'Configuration')
Widget leadSettingsReviewPreview() => SingleChildScrollView(
  child: LeadSettingsReviewView(
    state: LeadSettingsSyncState.of(
      const LeadSettingsReview(
        headRevision: 3,
        revision: 3,
        deviceName: 'Laptop',
        items: [
          LeadSettingsDifference(
            id: 'purpose',
            local: 'Answer in one sentence.',
            shared: 'Answer in two sentences.',
            change: LeadSettingsChange.both,
            confirm: true,
          ),
          LeadSettingsDifference(
            id: 'wakesADay',
            local: 200,
            shared: 50,
            change: LeadSettingsChange.elsewhere,
            suggested: LeadSettingsSide.shared,
          ),
        ],
        purpose: LeadPurposeReview(
          text: 'Answer in one sentence.',
          sharedBefore: true,
          suggestsUpload: true,
        ),
      ),
    ),
    onRefresh: () {},
    onHistory: () {},
    onRestore: (_) {},
    onRetry: () {},
    onChoice: (_, _) {},
    onConfirm: (_, _) {},
    onEditPurpose: (_) {},
    onCheckPurpose: () {},
    onSharePurpose: (_) {},
    onApply: (_) {},
  ),
);
