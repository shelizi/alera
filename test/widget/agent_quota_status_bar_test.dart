import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/surfaces/alera_hover_card.dart';
import 'package:alera/src/features/agent_quota/application/agent_quota_providers.dart';
import 'package:alera/src/features/agent_quota/domain/agent_quota.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_provider_icon.dart';
import 'package:alera/src/features/agent_quota/presentation/agent_quota_status_bar.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

part 'agent_quota_status_bar_test_support.dart';

void main() {
  testWidgets('only providers that were never set up share one entry', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[.codex, .kimi, .devin],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .codex,
            status: .error,
            error: 'Codex did not answer',
          ),
          _snapshot(
            provider: .devin,
            windows: <AgentQuotaWindow>[_window('Weekly', 100)],
          ),
          _snapshot(
            provider: .kimi,
            status: .unavailable,
            error: 'KIMI_API_KEY is not configured',
            notSetUp: true,
          ),
        ],
      ),
    );

    expect(find.text('Other providers: 1'), findsOneWidget);
    expect(find.text('Unavailable'), findsOneWidget);
    expect(find.text('0%'), findsOneWidget);
    expect(find.textContaining('KIMI_API_KEY'), findsNothing);

    await tester.tap(find.text('Other providers: 1'));
    await tester.pumpAndSettle();

    expect(find.text('Kimi - KIMI_API_KEY is not configured'), findsOneWidget);
  });

  testWidgets('shows each Codex account with its own quota and pin identity', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: [AgentQuotaProviderId.codex],
          codexProfiles: [
            CodexQuotaProfileSettings(alias: 'Work', profile: '/codex-work'),
          ],
        ),
        snapshots: [
          _snapshot(provider: .codex, windows: [_window('5 Hour', 20)]),
          _snapshot(
            provider: .codex,
            accountId: '/codex-work',
            displayName: 'Work',
            windows: [_window('5 Hour', 60)],
          ),
        ],
      ),
    );
    expect(find.text('Default'), findsOneWidget);
    expect(find.text('Work'), findsOneWidget);
  });

  testWidgets('quota hover card shows and ticks each reading timestamp', (
    tester,
  ) async {
    final now = DateTime.now().toUtc();
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[AgentQuotaProviderId.codex],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .codex,
            updatedAt: now.subtract(const Duration(seconds: 30)),
            windows: <AgentQuotaWindow>[_window('5 Hour', 20)],
          ),
        ],
      ),
    );

    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(tester.getCenter(find.text('80%')));
    await tester.pump(const Duration(milliseconds: 400));

    expect(find.text('Updated 30 seconds ago'), findsOneWidget);
    // The age is read from the real clock, which pump does not move.
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(seconds: 1)),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Updated 31 seconds ago'), findsOneWidget);

    await mouse.moveTo(const Offset(10, 10));
    // One frame for the exit delay and one for the card to fade out.
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('Updated 31 seconds ago'), findsNothing);
  });

  testWidgets('stale quotas keep their own last reading time', (tester) async {
    final now = DateTime.now().toUtc();
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[AgentQuotaProviderId.codex],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .codex,
            status: AgentQuotaStatus.stale,
            error: 'Quota provider request timed out',
            updatedAt: now.subtract(const Duration(minutes: 2)),
            windows: <AgentQuotaWindow>[_window('5 Hour', 20)],
          ),
        ],
      ),
    );

    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(tester.getCenter(find.text('80%')));
    await tester.pump(const Duration(milliseconds: 400));

    expect(find.text('Updated 2 minutes ago'), findsOneWidget);
  });

  testWidgets('shows all Claude profiles and Antigravity quotas at a glance', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[
            AgentQuotaProviderId.claude,
            AgentQuotaProviderId.agy,
          ],
          claudeProfiles: <ClaudeQuotaProfileSettings>[
            ClaudeQuotaProfileSettings(alias: 'cc41', profile: 'sonnet41'),
            ClaudeQuotaProfileSettings(alias: 'ccdev', profile: 'dev'),
          ],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .claude,
            accountId: 'dev',
            displayName: 'ignored-dev-label',
            windows: <AgentQuotaWindow>[_window('Weekly', 55)],
          ),
          _snapshot(
            provider: .claude,
            windows: <AgentQuotaWindow>[
              _window('5 Hour', 20),
              _window('Weekly', 40),
            ],
            buckets: <AgentQuotaBucket>[_bucket('Fable Weekly', 30)],
          ),
          _snapshot(
            provider: .claude,
            accountId: 'sonnet41',
            displayName: 'ignored-41-label',
            windows: <AgentQuotaWindow>[_window('Weekly', 50)],
          ),
          _snapshot(
            provider: .agy,
            buckets: <AgentQuotaBucket>[
              _bucket('Gemini Models - 5 Hour', 10),
              _bucket(
                'Gemini Models - Weekly',
                15,
                resetDescription: 'Refreshes in 101h 35m',
              ),
              _bucket('Claude And Gpt Models - 5 Hour', 25),
              _bucket('Claude And Gpt Models - Weekly', 35),
            ],
          ),
        ],
      ),
    );

    expect(find.text('5H'), findsOneWidget);
    expect(find.text('Fable'), findsOneWidget);
    expect(find.text('G·5H'), findsOneWidget);
    expect(find.text('G·W'), findsOneWidget);
    expect(find.text('C/G·5H'), findsOneWidget);
    expect(find.text('C/G·W'), findsOneWidget);
    expect(find.text('Ar·W'), findsNothing);
    expect(find.text('80%'), findsOneWidget);
    expect(find.text('60%'), findsOneWidget);
    expect(find.text('70%'), findsOneWidget);
    expect(find.text('Default'), findsOneWidget);
    expect(find.text('cc41'), findsOneWidget);
    expect(find.text('ccdev'), findsOneWidget);
    expect(
      tester.getCenter(find.text('Default')).dx,
      lessThan(tester.getCenter(find.text('cc41')).dx),
    );
    expect(
      tester.getCenter(find.text('cc41')).dx,
      lessThan(tester.getCenter(find.text('ccdev')).dx),
    );
    expect(find.byType(AgentQuotaProviderIcon), findsNWidgets(4));
    expect(find.byType(PopupMenuButton), findsNothing);
    expect(find.text('Claude Code'), findsNothing);
    expect(find.text('Antigravity'), findsNothing);
    // One hover card per pinned provider summary plus the overview button.
    expect(find.byType(AleraHoverCard), findsNWidgets(5));

    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: .zero);
    await mouse.moveTo(tester.getCenter(find.text('G·W')));
    await tester.pump(const Duration(milliseconds: 400));

    expect(find.text('Antigravity'), findsOneWidget);
    expect(find.text('Live'), findsOneWidget);
    expect(find.text('Gemini Models - Weekly'), findsOneWidget);
    expect(find.text('Gemini 4 Argon - Weekly'), findsNothing);
    expect(find.text('85% Left'), findsOneWidget);
    expect(find.text('Resets in 4d 5h 35m'), findsOneWidget);
    expect(
      tester
          .widgetList<LinearProgressIndicator>(
            find.byType(LinearProgressIndicator),
          )
          .map((indicator) => indicator.value),
      containsAll(<double>[0.9, 0.85, 0.75, 0.65]),
    );
    expect(
      tester.getTopLeft(find.text('Antigravity')).dy,
      lessThan(tester.getTopLeft(find.text('G·W')).dy),
    );
    expect(
      tester
          .widgetList<MouseRegion>(find.byType(MouseRegion))
          .where((region) => region.cursor == SystemMouseCursors.click),
      isNotEmpty,
    );

    await mouse.moveTo(const Offset(10, 10));
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text('Antigravity'), findsNothing);
  });

  testWidgets('places refresh after the last agent and rotates while loading', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        loading: true,
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .claude,
            windows: <AgentQuotaWindow>[_window('Weekly', 40)],
          ),
        ],
      ),
    );

    final refresh = find.byTooltip('Refreshing Quotas');
    final host = find.byIcon(AleraIcons.host);
    expect(refresh, findsOneWidget);
    expect(
      tester.getCenter(refresh).dx,
      greaterThan(tester.getCenter(host).dx),
    );
    expect(
      tester.getCenter(refresh).dx,
      greaterThan(tester.getCenter(find.text('60%')).dx),
    );

    final rotation = find.descendant(
      of: refresh,
      matching: find.byType(RotationTransition),
    );
    final before = tester.widget<RotationTransition>(rotation).turns.value;
    await tester.pump(const Duration(milliseconds: 300));
    expect(
      tester.widget<RotationTransition>(rotation).turns.value,
      isNot(before),
    );
    expect(find.text('60%'), findsOneWidget);
  });

  testWidgets('can hide Claude Default while keeping CCS profiles', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[AgentQuotaProviderId.claude],
          claudeDefaultEnabled: false,
          claudeProfiles: <ClaudeQuotaProfileSettings>[
            ClaudeQuotaProfileSettings(alias: 'ccdev', profile: 'dev'),
          ],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .claude,
            windows: <AgentQuotaWindow>[_window('Weekly', 40)],
          ),
          _snapshot(
            provider: .claude,
            accountId: 'dev',
            displayName: 'ignored-dev-label',
            windows: <AgentQuotaWindow>[_window('Weekly', 20)],
          ),
        ],
      ),
    );

    expect(find.text('Default'), findsNothing);
    expect(find.text('ccdev'), findsOneWidget);
    expect(find.text('80%'), findsOneWidget);
    expect(find.text('60%'), findsNothing);
  });

  testWidgets('uses the configured provider display order', (tester) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[
            AgentQuotaProviderId.agy,
            AgentQuotaProviderId.claude,
          ],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .claude,
            windows: <AgentQuotaWindow>[_window('Weekly', 40)],
          ),
          _snapshot(
            provider: .agy,
            buckets: <AgentQuotaBucket>[_bucket('Gemini Models - Weekly', 15)],
          ),
        ],
      ),
    );

    expect(find.text('Default'), findsNothing);
    expect(
      tester.getCenter(find.text('G·W')).dx,
      lessThan(tester.getCenter(_claudeProviderIcon()).dx),
    );
  });

  testWidgets('offers Try With TUI only for Claude profiles that are not ok', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[
            AgentQuotaProviderId.claude,
            AgentQuotaProviderId.agy,
          ],
          claudeProfiles: <ClaudeQuotaProfileSettings>[
            ClaudeQuotaProfileSettings(alias: 'ccdev', profile: 'dev'),
          ],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .claude,
            windows: <AgentQuotaWindow>[_window('Weekly', 40)],
          ),
          _snapshot(
            provider: .claude,
            accountId: 'dev',
            displayName: 'ignored-dev-label',
            status: .unavailable,
            error: 'OAuth Unavailable',
          ),
          _snapshot(
            provider: .agy,
            status: .error,
            error: 'TUI Failed',
            buckets: <AgentQuotaBucket>[_bucket('Gemini Models - Weekly', 15)],
          ),
        ],
      ),
    );

    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: .zero);

    await mouse.moveTo(tester.getCenter(find.text('Default')));
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('Try With TUI'), findsNothing);

    await mouse.moveTo(const Offset(10, 10));
    await tester.pump(const Duration(milliseconds: 300));

    await mouse.moveTo(tester.getCenter(find.text('ccdev')));
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('Try With TUI'), findsOneWidget);

    await mouse.moveTo(const Offset(10, 10));
    await tester.pump(const Duration(milliseconds: 300));

    await mouse.moveTo(tester.getCenter(find.text('G·W')));
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('Try With TUI'), findsNothing);
  });

  testWidgets('capitalizes MiniMax model names in the hover card', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[
            AgentQuotaProviderId.minimax,
          ],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .minimax,
            displayName: 'MiniMax',
            buckets: <AgentQuotaBucket>[_bucket('general Weekly', 0)],
          ),
        ],
      ),
    );

    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: .zero);
    expect(find.text('G·W'), findsOneWidget);
    await mouse.moveTo(tester.getCenter(find.text('G·W')));
    await tester.pump(const Duration(milliseconds: 400));

    expect(find.text('General Weekly'), findsOneWidget);
  });

  testWidgets('shows Devin daily and weekly quota in the status bar', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[AgentQuotaProviderId.devin],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .devin,
            displayName: 'Devin',
            windows: <AgentQuotaWindow>[
              _window('Daily', 30),
              _window('Weekly', 50),
            ],
          ),
        ],
      ),
    );

    expect(find.text('D'), findsOneWidget);
    expect(find.text('70%'), findsOneWidget);
    expect(find.text('W'), findsOneWidget);
    expect(find.text('50%'), findsOneWidget);
    expect(find.byType(AgentQuotaProviderIcon), findsOneWidget);
    expect(
      tester.getCenter(find.text('D')).dx,
      lessThan(tester.getCenter(find.text('W')).dx),
    );
  });

  testWidgets('pins the provider card on click until the next click', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[
            AgentQuotaProviderId.claude,
            AgentQuotaProviderId.agy,
          ],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .claude,
            windows: <AgentQuotaWindow>[_window('Weekly', 40)],
          ),
          _snapshot(
            provider: .agy,
            buckets: <AgentQuotaBucket>[_bucket('Gemini Models - Weekly', 15)],
          ),
        ],
      ),
    );

    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(location: .zero);

    await tester.tap(find.text('G·W'), kind: .mouse);
    await tester.pumpAndSettle();
    expect(find.text('Antigravity'), findsOneWidget);

    // The pointer left the entry, so only the pin keeps the card open.
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Antigravity'), findsOneWidget);

    // A second card must not overlap the pinned one. The status bar shows the
    // bare reading while the card spells it out as "60% Left".
    final claudeEntry = find.text('60%');
    await tester.tap(claudeEntry, kind: .mouse);
    await tester.pumpAndSettle();
    expect(find.text('Antigravity'), findsNothing);
    expect(find.text('Claude Code'), findsOneWidget);

    await tester.tap(claudeEntry, kind: .mouse);
    await tester.pumpAndSettle();
    expect(find.text('Claude Code'), findsNothing);
  });

  testWidgets('closes the pinned card when clicking outside of it', (
    tester,
  ) async {
    await tester.pumpWidget(
      _wrap(
        settings: const AgentQuotaHostSettings(
          enabledProviders: <AgentQuotaProviderId>[AgentQuotaProviderId.agy],
        ),
        snapshots: <AgentQuotaSnapshot>[
          _snapshot(
            provider: .agy,
            buckets: <AgentQuotaBucket>[_bucket('Gemini Models - Weekly', 15)],
          ),
        ],
      ),
    );

    await tester.tap(find.text('G·W'), kind: .mouse);
    await tester.pumpAndSettle();
    expect(find.text('Antigravity'), findsOneWidget);

    await tester.tapAt(const Offset(20, 20), kind: .mouse);
    await tester.pumpAndSettle();
    expect(find.text('Antigravity'), findsNothing);
  });

  test('refreshes quotas automatically every fifteen minutes', () {
    expect(agentQuotaRefreshInterval, const Duration(minutes: 15));
  });
}
