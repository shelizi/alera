part of 'workspace_workbench_view.dart';

class const _DraggableWorkspaceTabChip({
  required final Workspace workspace,
  required final WorkspaceSourceControlScope? sourceControlScope,
  required final String groupId,
  required final WorkspaceTabRecord tab,
  required final bool active,
  required final TerminalRuntime terminalRuntime,
  required final AgentStatusEntry? status,
  required final bool liveStatus,
  required final List<WorkspaceTabRecord> groupTabs,
  required final VoidCallback onSelect,
  required final VoidCallback onClose,
  required final ValueChanged<List<String>> onCloseTabs,
  required final ValueChanged<String> onRename,
  final OpenExternalTerminalCallback? onOpenExternalTerminal,
  required final ValueChanged<WorkbenchDropZone> onSplit,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tabDragController = _WorkbenchTabDragScope.controllerOf(context);
    // peek, not sessionFor: building a handle here allocated a full xterm
    // buffer for every tab of the active workspace, including ones the user
    // never opened. Selecting the tab is what actually needs a session.
    final session = tab.kind == WorkspaceTabKind.terminal
        ? terminalRuntime.peekSession(tab.id)
        : null;
    void selectAndFocus() {
      onSelect();
      if (tab.kind != WorkspaceTabKind.terminal) {
        return;
      }
      terminalRuntime.sessionFor(workspace: workspace, tab: tab).requestFocus();
    }

    return Padding(
      padding: const EdgeInsets.only(right: AleraTokens.space8),
      child: Draggable<_WorkspaceTabDragData>(
        key: ValueKey<String>('workspace-tab-chip:${tab.id}'),
        // Keep the drag avatar's origin at the pointer so releasing just
        // outside the native HWND is recognized as an external drop.
        dragAnchorStrategy: pointerDragAnchorStrategy,
        onDragStarted: () {
          tabDragController.begin();
          // Flutter can only draw its avatar inside the Alera HWND.
          unawaited(
            detachedTabDragPreview.start(
              session?.displayTitle ?? _workspaceTabTitle(tab),
            ),
          );
        },
        onDragEnd: (details) async {
          tabDragController.finishAfterLayout();
          unawaited(detachedTabDragPreview.stop());
          if (details.wasAccepted ||
              defaultTargetPlatform != TargetPlatform.windows) {
            return;
          }
          final overlay = Overlay.maybeOf(context);
          final render = overlay?.context.findRenderObject();
          if (render is! RenderBox || !render.hasSize) return;
          final local = render.globalToLocal(details.offset);
          // Flutter's drag overlay can report its last position at the
          // edge of a native window. Prefer the actual Win32 cursor hit test
          // over its local geometry when Windows exposes that channel.
          var outsideWindow = !(Offset.zero & render.size)
              .inflate(20)
              .contains(local);
          try {
            final insideNative = await const MethodChannel(
              'dev.leynier.alera/detached_tabs',
            ).invokeMethod<bool>('isCursorOverWindow');
            if (insideNative != null) outsideWindow = !insideNative;
          } catch (_) {
            // Older test builds may not register the native channel.
          }
          if (!outsideWindow || !context.mounted) return;
          if (detachedTabWindows.isDetached(tab.id) ||
              detachedTabWindows.isLaunching(tab.id)) {
            return;
          }
          final descriptor = DetachedTabDescriptor(
            workspace: workspace,
            tab: tab,
          );
          final sharesSession = detachedTabWindows.willShareSession(descriptor);
          final registry = ref.read(editorSessionRegistryProvider);
          if (!sharesSession && registry.isDirty(tab.id)) {
            AleraToast.publish(
              message: 'Save this file before detaching its tab.',
            );
            return;
          }
          if (tab.isPreview) {
            _KeepPreviewTabScope.maybeOf(context)?.call(tab.id);
          }
          // Dropping over an existing shared detached window merges the tab
          // into its strip instead of spawning another native window. Kinds
          // the shared backend cannot host keep the legacy detach path.
          final mergeTarget = sharesSession
              ? detachedTabWindows.sharedViewUnderCursor()
              : null;
          unawaited(
            (mergeTarget == null
                    ? detachedTabWindows.detach(descriptor)
                    : detachedTabWindows.mergeSharedDetachedTab(
                        descriptor,
                        mergeTarget,
                      ))
                .then((created) {
                  if (!created) {
                    AleraToast.publish(
                      message: mergeTarget == null
                          ? 'Could not open detached window.'
                          : 'Could not merge tab into that window.',
                    );
                  } else if (!sharesSession &&
                      tab.kind == WorkspaceTabKind.terminal) {
                    // Keep the PTY alive in the shared terminal host, but
                    // release the primary process renderer/attachment.
                    terminalRuntime.releaseTab(tab.id);
                  }
                })
                .catchError((Object _) {
                  AleraToast.publish(
                    message: 'Could not open detached window.',
                  );
                }),
          );
        },
        onDraggableCanceled: (_, _) {
          tabDragController.finishAfterLayout();
          unawaited(detachedTabDragPreview.stop());
        },
        data: _WorkspaceTabDragData(
          workspaceId: workspace.id,
          sourceGroupId: groupId,
          tabId: tab.id,
          kind: tab.kind,
          sourceHostId: workspace.hostId,
        ),
        feedback: _DraggedTabFeedback(
          tab: tab,
          title: session?.displayTitle ?? _workspaceTabTitle(tab),
        ),
        childWhenDragging: Opacity(
          opacity: 0.45,
          child: _WorkspaceTabChip(
            workspace: workspace,
            sourceControlScope: sourceControlScope,
            tab: tab,
            terminalSession: session,
            status: status,
            liveStatus: liveStatus,
            active: active,
            groupTabs: groupTabs,
            onTap: selectAndFocus,
            onClose: onClose,
            onCloseTabs: onCloseTabs,
            onRename: onRename,
            onOpenExternalTerminal: onOpenExternalTerminal,
            onSplit: onSplit,
          ),
        ),
        child: _WorkspaceTabChip(
          workspace: workspace,
          sourceControlScope: sourceControlScope,
          tab: tab,
          terminalSession: session,
          status: status,
          liveStatus: liveStatus,
          active: active,
          groupTabs: groupTabs,
          onTap: selectAndFocus,
          onClose: onClose,
          onCloseTabs: onCloseTabs,
          onRename: onRename,
          onOpenExternalTerminal: onOpenExternalTerminal,
          onSplit: onSplit,
        ),
      ),
    );
  }
}

class const _WorkspaceTabChip({
  required final Workspace workspace,
  required final WorkspaceSourceControlScope? sourceControlScope,
  required final WorkspaceTabRecord tab,
  required final TerminalSessionHandle? terminalSession,
  required final AgentStatusEntry? status,
  required final bool liveStatus,
  required final bool active,
  required final List<WorkspaceTabRecord> groupTabs,
  required final VoidCallback onTap,
  required final VoidCallback onClose,
  required final ValueChanged<List<String>> onCloseTabs,
  required final ValueChanged<String> onRename,
  final OpenExternalTerminalCallback? onOpenExternalTerminal,
  required final ValueChanged<WorkbenchDropZone> onSplit,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    ref.watch(agentTitleAvailableProvider);
    ref.watch(automaticTabTitleAvailableProvider);
    final AgentSessionPresentation? presentation;
    if (tab.kind == WorkspaceTabKind.terminal) {
      final preferences = ref.watch(
        settingsControllerProvider.select(
          (settings) => (
            summaries: settings.agents.showTaskSummariesInSidebar,
            titles: settings.agents.showTabTitlesInSidebar,
          ),
        ),
      );
      AgentSessionPresentation? project(AgentStatusEntry? entry) =>
          agentSessionPresentation(
            tab: tab,
            status: entry,
            showTaskSummaries: preferences.summaries,
            showTabTitle: preferences.titles,
          );
      // Only the displayed fields of this exact Agent can rebuild its chip.
      presentation = liveStatus
          ? ref.watch(
              agentStatusControllerProvider.select(
                (statuses) => project(statuses[tab.terminalSessionId]),
              ),
            )
          : project(status);
    } else {
      presentation = null;
    }
    final session = terminalSession;
    if (session == null) {
      return _buildChip(context, _workspaceTabTitle(tab), ref, presentation);
    }
    // Title only: listening to the whole session rebuilt every chip on each
    // OSC title change, which shells emit per prompt.
    return ValueListenableBuilder<String>(
      valueListenable: session.titleListenable,
      builder: (context, title, _) =>
          _buildChip(context, title, ref, presentation),
    );
  }

  Widget _buildChip(
    BuildContext context,
    String title,
    WidgetRef ref,
    AgentSessionPresentation? presentation,
  ) {
    final caption = presentation?.taskTitle ?? title;
    final externalPath = tab.externalFilePath;
    final tooltip = externalPath != null
        ? '$externalPath\n${context.tr('Outside the project')}'
        : presentation == null
        ? caption
        : agentSessionTooltip(presentation, (label) => context.tr(label));
    return GestureDetector(
      onSecondaryTapDown: (details) =>
          unawaited(_openContextMenu(context, details.globalPosition, ref)),
      // Middle-click release closes the tab, same as the X affordance.
      onTertiaryTapUp: (_) => onClose(),
      child: Material(
        color: active ? AleraTokens.surfaceElevated : AleraTokens.surface,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        child: InkWell(
          onTap: onTap,
          mouseCursor: SystemMouseCursors.click,
          borderRadius: .circular(AleraTokens.radiusMd),
          child: Container(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space6,
              vertical: AleraTokens.space6,
            ),
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
              border: Border.all(
                color: active ? AleraTokens.border : AleraTokens.borderSubtle,
              ),
            ),
            child: Row(
              mainAxisSize: .min,
              children: <Widget>[
                Tooltip(
                  message: tooltip,
                  constraints: const BoxConstraints(maxWidth: 480),
                  child: _WorkspaceTabLeadingIcon(
                    tab: tab,
                    agentType: presentation?.agentType,
                    color: active
                        ? AleraTokens.foreground
                        : AleraTokens.foregroundMuted,
                  ),
                ),
                const SizedBox(width: AleraTokens.space4),
                _WorkspaceTabAttentionDot(
                  sessionId: tab.terminalSessionId,
                  snapshot: status,
                  liveStatus: liveStatus,
                ),
                const SizedBox(width: AleraTokens.space4),
                ConstrainedBox(
                  constraints: BoxConstraints(
                    maxWidth: presentation != null
                        ? 180
                        : _tabTitleMaxWidth(tab.kind),
                  ),
                  child: Tooltip(
                    message: tooltip,
                    constraints: const BoxConstraints(maxWidth: 480),
                    child: Text(
                      caption,
                      maxLines: 1,
                      softWrap: false,
                      overflow: .ellipsis,
                      style: Theme.of(context).textTheme.bodySmall?.copyWith(
                        color: active
                            ? AleraTokens.foreground
                            : AleraTokens.foregroundMuted,
                        fontStyle: tab.isPreview
                            ? FontStyle.italic
                            : FontStyle.normal,
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: AleraTokens.space4),
                if (externalPath != null) ...<Widget>[
                  Tooltip(
                    message: tooltip,
                    constraints: const BoxConstraints(maxWidth: 480),
                    child: const Icon(
                      AleraIcons.external,
                      key: Key('workspace-tab-outside-project'),
                      size: 12,
                      color: AleraTokens.foregroundFaint,
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space4),
                ],
                TerminalExecutionOriginBadge(tab: tab),
                if (liveStatus &&
                    tab.kind == WorkspaceTabKind.terminal &&
                    (tab.payload['agentType'] is String ||
                        tab.payload['agentProfileId'] is String ||
                        tab.payload['agentProfileLaunchV1'] is Map))
                  _BuiltinMcpTabIndicator(tab: tab),
                if (detachedTabWindows.isLaunching(tab.id)) ...<Widget>[
                  const Tooltip(
                    message: 'Opening separate window...',
                    child: SizedBox.square(
                      dimension: 12,
                      child: CircularProgressIndicator(strokeWidth: 1.5),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space4),
                ],
                if (tab.isPinned) ...<Widget>[
                  const Tooltip(
                    message: 'Pinned tab',
                    child: Icon(
                      AleraIcons.pin,
                      size: 12,
                      color: AleraTokens.foregroundMuted,
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space4),
                ],
                if (tab.payload['agentTitleStatus'] == 'generating') ...[
                  const Tooltip(
                    message: 'Generating title...',
                    child: Icon(
                      AleraIcons.loading,
                      size: AleraTokens.iconSm,
                      color: AleraTokens.foregroundMuted,
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space4),
                ],
                InkWell(
                  onTap: onClose,
                  mouseCursor: SystemMouseCursors.click,
                  borderRadius: .circular(AleraTokens.radiusSm),
                  child: const Padding(
                    padding: EdgeInsets.all(2),
                    child: Icon(
                      AleraIcons.close,
                      size: 12,
                      color: AleraTokens.foregroundMuted,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

typedef _BuiltinMcpTabIdentity = (String, String, String);

/// Shared by every local Agent tab in both panes. Changes invalidate a single
/// Host snapshot, not one request/timer per tab. A disconnected transport
/// immediately clears the previous positive observations.
final _builtinMcpTabStatusesProvider =
    StreamProvider.autoDispose<Map<_BuiltinMcpTabIdentity, String>>((ref) {
      final client = ref.watch(runtimeHostClientProvider);
      final output = StreamController<Map<_BuiltinMcpTabIdentity, String>>();
      var disposed = false;
      var refreshing = false;
      var queued = false;
      var generation = 0;
      Future<void> refresh() async {
        if (disposed) return;
        if (refreshing) {
          queued = true;
          generation++;
          return;
        }
        refreshing = true;
        try {
          do {
            queued = false;
            final requested = ++generation;
            try {
              final snapshot = await client.runtimeRequest(
                'desktopSettings.get',
              );
              if (disposed || requested != generation) continue;
              final diagnostics = snapshot is Map
                  ? snapshot['builtinMcpDiagnostics']
                  : null;
              final sessions = diagnostics is Map
                  ? diagnostics['sessions']
                  : null;
              final statuses = <_BuiltinMcpTabIdentity, String>{};
              if (sessions is List) {
                for (final item in sessions.whereType<Map>()) {
                  final handle = item['handle'];
                  final workspaceId = item['workspaceId'];
                  final tabId = item['tabId'];
                  final status = item['status'];
                  if (handle is String &&
                      workspaceId is String &&
                      tabId is String &&
                      status is String &&
                      _builtinMcpStatusLabel(status) != null) {
                    statuses[(workspaceId, tabId, handle)] = status;
                  }
                }
              }
              output.add(Map.unmodifiable(statuses));
            } catch (_) {
              if (!disposed && requested == generation) output.add(const {});
            }
          } while (queued && !disposed);
        } finally {
          refreshing = false;
        }
      }

      final subscription = client.runtimeEvents.listen((event) {
        if (event.name == aleraRuntimeHostDisconnectedEvent) {
          generation++;
          queued = false;
          if (!disposed) output.add(const {});
        } else if (event.name == 'builtinMcpChanged' ||
            event.name == aleraRuntimeHostConnectedEvent) {
          unawaited(refresh());
        }
      });
      ref.onDispose(() {
        disposed = true;
        unawaited(subscription.cancel());
        unawaited(output.close());
      });
      unawaited(refresh());
      return output.stream;
    });

String? _builtinMcpStatusLabel(String? status) => switch (status) {
  'connected' => 'MCP connected',
  'awaiting_discovery' => 'MCP awaiting discovery',
  'disconnected' => 'MCP disconnected',
  'disabled' => 'MCP disabled',
  'unsupported' => 'MCP unsupported',
  'not_injected' => 'MCP not registered',
  'setting_unavailable' => 'MCP unavailable',
  _ => null,
};

class const _BuiltinMcpTabIndicator({required final WorkspaceTabRecord tab})
    extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final identity = (tab.workspaceId, tab.id, tab.terminalSessionId);
    final status = ref.watch(
      _builtinMcpTabStatusesProvider.select(
        (snapshot) => snapshot.asData?.value[identity],
      ),
    );
    final label = _builtinMcpStatusLabel(status);
    if (label == null) return const SizedBox.shrink();
    final color = switch (status) {
      'connected' => const Color(0xff47b879),
      'awaiting_discovery' => const Color(0xffd6a74c),
      'disconnected' ||
      'not_injected' ||
      'setting_unavailable' => const Color(0xffe07a73),
      _ => AleraTokens.foregroundMuted,
    };
    return Padding(
      padding: const EdgeInsets.only(right: AleraTokens.space4),
      child: Tooltip(
        message: context.tr(label),
        child: Text(
          'MCP',
          style: Theme.of(context).textTheme.labelSmall?.copyWith(color: color),
        ),
      ),
    );
  }
}

typedef _TabAttentionVisual = ({String? tooltip, Color? color});

_TabAttentionVisual _tabAttentionVisual(
  AgentStatusEntry? status,
  DateTime? acknowledgedAt,
) {
  if (status == null) return (tooltip: null, color: null);
  final acknowledged =
      status.state == AgentStatusState.done &&
      acknowledgedAt == status.stateStartedAt;
  return (
    tooltip: workbenchTabAttentionTooltip(
      status: status,
      completionAcknowledged: acknowledged,
    ),
    color: workbenchTabAttentionDotColor(
      status: status,
      completionAcknowledged: acknowledged,
    ),
  );
}

// Equality of the small record suppresses tool-only and transcript-only
// changes even when the controller publishes a new AgentStatusEntry.
final _liveTabAttentionProvider = Provider.autoDispose
    .family<_TabAttentionVisual, String>((ref, sessionId) {
      final status = ref.watch(
        agentStatusControllerProvider.select((statuses) => statuses[sessionId]),
      );
      final acknowledgedAt = status?.state == AgentStatusState.done
          ? ref.watch(
              workbenchTabCompletionAcknowledgementsControllerProvider.select(
                (acknowledged) => acknowledged[sessionId],
              ),
            )
          : null;
      return _tabAttentionVisual(status, acknowledgedAt);
    });

class const _WorkspaceTabAttentionDot({
  required final String sessionId,
  required final AgentStatusEntry? snapshot,
  required final bool liveStatus,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final visual = liveStatus
        ? ref.watch(_liveTabAttentionProvider(sessionId))
        : _tabAttentionVisual(
            snapshot,
            snapshot?.state == AgentStatusState.done
                ? ref.watch(
                    workbenchTabCompletionAcknowledgementsControllerProvider
                        .select((acknowledged) => acknowledged[sessionId]),
                  )
                : null,
          );
    return SizedBox.square(
      dimension: 6,
      child: visual.tooltip == null
          ? const SizedBox.shrink()
          : Tooltip(
              message: visual.tooltip!,
              child: AleraStatusDot(active: true, size: 6, color: visual.color),
            ),
    );
  }
}

enum _TabMenuAction {
  splitUp,
  splitDown,
  splitLeft,
  splitRight,
  moveToMainWindow,
  keepOpen,
  togglePin,
  reloadDocument,
  openWithDefaultApplication,
  revealInFileManager,
  viewFileHistory,
  compareLatestGitRevision,
  compareGitBranch,
  close,
  closeOthers,
  closeRight,
  changeTitle,
  generateTitle,
  useAutomaticTitle,
  toggleChat,
  openExternalTerminal,
  detachWindow,
}

class const _WorkspaceTabLeadingIcon({
  required final WorkspaceTabRecord tab,
  required final Color color,
  final AgentType? agentType,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (tab.kind == WorkspaceTabKind.terminal && agentType != null) {
      return AgentIdentityIcon(agentType: agentType!, color: color, size: 12);
    }
    return switch (tab.kind) {
      WorkspaceTabKind.editor ||
      WorkspaceTabKind.markdownViewer ||
      WorkspaceTabKind.pdf => AleraFileIcon(
        pathOrName: tab.filePath ?? tab.externalFilePath ?? tab.title,
        kind: .file,
        size: 12,
        fallbackColor: color,
      ),
      WorkspaceTabKind.gitDiff => Icon(
        AleraIcons.gitBranch,
        size: 12,
        color: color,
      ),
      WorkspaceTabKind.webPreview => Icon(
        AleraIcons.public,
        size: 12,
        color: color,
      ),
      WorkspaceTabKind.gitHistory => Icon(
        AleraIcons.gitGraph,
        size: 12,
        color: color,
      ),
      WorkspaceTabKind.terminal => Icon(
        AleraIcons.terminal,
        size: 12,
        color: color,
      ),
    };
  }
}

double _tabTitleMaxWidth(WorkspaceTabKind kind) {
  return switch (kind) {
    WorkspaceTabKind.editor ||
    WorkspaceTabKind.markdownViewer ||
    WorkspaceTabKind.pdf ||
    WorkspaceTabKind.gitDiff ||
    WorkspaceTabKind.gitHistory ||
    WorkspaceTabKind.webPreview => 180,
    WorkspaceTabKind.terminal => 92,
  };
}

class const _DraggedTabFeedback({
  required final WorkspaceTabRecord tab,
  required final String title,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Material(
      color: AleraTokens.surfaceElevated,
      borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
      child: Container(
        constraints: const BoxConstraints(minWidth: 140, maxWidth: 220),
        padding: const EdgeInsets.symmetric(
          horizontal: AleraTokens.space8,
          vertical: AleraTokens.space6,
        ),
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
          border: Border.all(color: AleraTokens.border),
          boxShadow: const <BoxShadow>[
            BoxShadow(
              color: AleraTokens.shadowSoft,
              blurRadius: AleraTokens.space12,
            ),
          ],
        ),
        child: Row(
          mainAxisSize: .min,
          children: <Widget>[
            _WorkspaceTabLeadingIcon(tab: tab, color: AleraTokens.foreground),
            const SizedBox(width: AleraTokens.space8),
            Flexible(
              child: Text(
                title,
                maxLines: 1,
                overflow: .ellipsis,
                style: AleraTokens.monoStyle.copyWith(
                  fontSize: 11,
                  color: AleraTokens.foreground,
                  fontStyle: tab.isPreview
                      ? FontStyle.italic
                      : FontStyle.normal,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
