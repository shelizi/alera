import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:flutter/material.dart';

/// The shared Agent type dropdown in the look of the mobile app. The browser
/// client uses it too, so the labels come from the caller.
class const MobileAgentTypeFilterMenu({
  super.key,
  required final List<AgentTypeFilterOption> options,
  required final ValueChanged<String> onToggle,
  required final VoidCallback onClear,
  required final Widget Function(String provider, double size) agentIcon,
  required final String keyPrefix,
  required final String allAgentsLabel,
  required final String allLabel,

  /// Names a choice of more than one type.
  required final String Function(int count) countLabel,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AgentTypeFilterMenu(
    options: options,
    onToggle: onToggle,
    onClear: onClear,
    agentIcon: agentIcon,
    keyPrefix: keyPrefix,
    allAgentsLabel: allAgentsLabel,
    allLabel: allLabel,
    countLabel: countLabel,
    checkIcon: AleraIcons.check,
    menuStyle: MenuStyle(
      backgroundColor: const WidgetStatePropertyAll(AleraTokens.surface),
      shape: WidgetStatePropertyAll(
        RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
          side: const BorderSide(color: AleraTokens.border),
        ),
      ),
    ),
    trigger: (key, label, onTap) => AleraDropdownTrigger(
      key: key,
      label: label,
      tapHeight: AleraTokens.minTapTarget,
      onTap: onTap,
    ),
  );
}
