/// The connection layer the web client shares with the mobile app: account API,
/// encrypted relay transport, runtime RPC client and the common theme.
library;

export 'package:alera_mobile/src/app/theme/alera_theme.dart';
export 'package:alera_mobile/src/app/theme/alera_tokens.dart';
export 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
export 'package:alera_mobile/src/design_system/feedback/alera_status_dot.dart';
export 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
export 'package:alera_mobile/src/features/accounts/domain/cloud_account_session.dart';
export 'package:alera_mobile/src/features/accounts/domain/cloud_device.dart';
export 'package:alera_mobile/src/features/accounts/infra/alera_cloud_api.dart';
export 'package:alera_mobile/src/features/accounts/infra/device_key_proof.dart';
export 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
export 'package:alera_mobile/src/features/runtime/domain/connection_attempt.dart';
export 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';
export 'package:alera_mobile/src/features/runtime/domain/host_retry_policy.dart';
export 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
export 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
export 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
export 'package:alera_mobile/src/features/runtime/domain/workspace_creation_result.dart';
export 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
export 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
export 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
export 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
export 'package:alera_mobile/src/features/runtime/infra/relay_crypto.dart';
export 'package:alera_mobile/src/features/workbench/application/deferred_workspace_setup_launcher.dart';
export 'package:alera_mobile/src/features/workbench/application/mobile_list_refresh_gate.dart';
export 'package:alera_mobile/src/features/workbench/application/mobile_workspace_change_observer.dart';
export 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
export 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
export 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
export 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart';
export 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
export 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
export 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_syntax_controller.dart';
