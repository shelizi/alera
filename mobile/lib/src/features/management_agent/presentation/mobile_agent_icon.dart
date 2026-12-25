import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
import 'package:flutter/widgets.dart';

/// The logo of the Agent behind a chat.
Widget mobileAgentIcon(String provider, double size) =>
    AgentIdentityIcon(agentType: provider, size: size, showTooltip: false);
