// ignore_for_file: library_private_types_in_public_api

import 'dart:async';

import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/ai_assist/application/agent_title_providers.dart';
import 'package:alera/src/features/agent_profiles/application/local_agent_providers.dart';
import 'package:alera/src/design_system/feedback/alera_status_dot.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/features/projects/domain/project.dart';
import 'package:alera/src/features/projects/application/project_providers.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/application/workspace_folder_opener.dart';
import 'package:alera/src/features/workbench/application/workbench_providers.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as workspace_native;
import 'package:alera/src/features/workbench/application/terminal_runtime_lifecycle.dart';
import 'package:alera/src/shared/infra/process/process_runner.dart';
import 'package:alera/src/features/workbench/presentation/terminal_runtime.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/presentation/workspace_workbench_view.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:desktop_drop/desktop_drop.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import '../unit/fake_git_backend.dart';

part 'workspace_workbench_view_helper_test_cases.dart';
part 'workspace_workbench_view_pane_test_cases.dart';
part 'workspace_workbench_view_file_drop_test_cases.dart';
part 'workspace_workbench_view_tab_drop_test_cases.dart';
part 'workspace_workbench_view_tab_test_cases.dart';
part 'workspace_workbench_view_tab_i18n_test_cases.dart';
part 'workspace_workbench_view_tab_chip_test_cases.dart';
part 'workspace_workbench_view_preview_tab_test_cases.dart';
part 'workspace_workbench_view_test_harness.dart';

late _FakeTerminalRuntime terminalRuntime;
late List<String?> createdTabs;
late List<({AgentType agentType, String? targetGroupId})> createdAgentTabs;
late List<_SelectedTabAction> selectedTabs;
late List<String> closedTabs;
late List<List<String>> closedTabGroups;
late List<String> renamedTabs;
late List<_MovedTabAction> movedTabs;
late List<_SplitGroupAction> splitGroups;
late List<String> mergedGroups;
late List<_UpdatedSplitRatioAction> updatedRatios;

void main() {
  _registerWorkspaceWorkbenchViewHelperTests();
  group('WorkspaceWorkbenchView', () {
    setUp(() {
      terminalRuntime = _FakeTerminalRuntime();
      createdTabs = <String?>[];
      createdAgentTabs = <({AgentType agentType, String? targetGroupId})>[];
      selectedTabs = <_SelectedTabAction>[];
      closedTabs = <String>[];
      closedTabGroups = <List<String>>[];
      renamedTabs = <String>[];
      movedTabs = <_MovedTabAction>[];
      splitGroups = <_SplitGroupAction>[];
      mergedGroups = <String>[];
      updatedRatios = <_UpdatedSplitRatioAction>[];
    });

    _registerWorkspaceWorkbenchViewPaneTests();
    _registerWorkspaceWorkbenchViewTabTests();
    _registerWorkspaceWorkbenchViewTabI18nTests();
    _registerWorkspaceWorkbenchViewTabChipTests();
    _registerWorkspaceWorkbenchViewPreviewTabTests();
    _registerWorkspaceWorkbenchViewTabDropTests();
    _registerWorkspaceWorkbenchViewFileDropTests();
  });
}
