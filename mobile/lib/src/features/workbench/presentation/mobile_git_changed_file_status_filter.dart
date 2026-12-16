import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_browser_search.dart';
import 'package:flutter/material.dart';

class MobileGitChangedFileStatusFilter extends StatelessWidget {
  const MobileGitChangedFileStatusFilter({
    super.key,
    required this.selected,
    required this.onChanged,
  });

  final MobileGitChangedFileStatus selected;
  final ValueChanged<MobileGitChangedFileStatus> onChanged;

  static String label(MobileGitChangedFileStatus status) => switch (status) {
    MobileGitChangedFileStatus.all => 'All Statuses',
    MobileGitChangedFileStatus.added => 'Added (A)',
    MobileGitChangedFileStatus.modified => 'Modified (M)',
    MobileGitChangedFileStatus.deleted => 'Deleted (D)',
    MobileGitChangedFileStatus.renamed => 'Renamed (R)',
    MobileGitChangedFileStatus.copied => 'Copied (C)',
  };

  @override
  Widget build(BuildContext context) => AleraDropdownField(
    value: selected,
    entries: [
      for (final status in MobileGitChangedFileStatus.values)
        AleraDropdownFieldEntry(
          value: status,
          label: mobileText(context, label(status)),
        ),
    ],
    onChanged: onChanged,
  );
}
