part of 'ai_assist_service_test.dart';

void _registerAgyAiAssistTests() {
  test('parses agy model output as exact ids with readable labels', () {
    final models = parseAgyModels('''
Available models:
- gemini-3.6-flash-high
gemini-3.1-pro-low
claude-opus-4-6-thinking
Gemini 3.5 Flash (Medium)
''');

    expect(models.map((model) => model.id), <String>[
      'gemini-3.6-flash-high',
      'gemini-3.1-pro-low',
      'claude-opus-4-6-thinking',
      'Gemini 3.5 Flash (Medium)',
    ]);
    expect(models.map((model) => model.label), <String>[
      'Gemini 3.6 Flash (High)',
      'Gemini 3.1 Pro (Low)',
      'Claude Opus 4.6 (Thinking)',
      'Gemini 3.5 Flash (Medium)',
    ]);
  });

  test('reads the ids and names that agy lists behind a tab', () {
    final models = parseAgyModels(
      'Fetching available models...\r\n'
      'gemini-4-neon-high\tGemini Neon (High)\r\n'
      'claude-opus-5-5-low\tClaude Opus 5.5 (Low)\r\n',
    );

    expect(models.map((model) => (model.id, model.label)), <(String, String)>[
      ('gemini-4-neon-high', 'Gemini Neon (High)'),
      ('claude-opus-5-5-low', 'Claude Opus 5.5 (Low)'),
    ]);
  });

  test('uses only the id of a model that was saved with its name', () {
    const saved = 'gemini-4-neon-high\tGemini Neon (High)';
    const settings = AiAssistSettings(
      agent: 'agy',
      selectedModelByAgent: <String, String>{'agy': saved},
      discoveredModelsByAgent: <String, List<AiAssistDiscoveredModel>>{
        'agy': <AiAssistDiscoveredModel>[
          AiAssistDiscoveredModel(id: saved, label: saved),
        ],
      },
      promptSettingsByOperation: <AiAssistOperation, AiAssistPromptSettings>{
        AiAssistOperation.commitMessage: AiAssistPromptSettings(model: saved),
      },
    );

    expect(settings.modelForType(AgentType.agy), 'gemini-4-neon-high');
    expect(
      settings.modelForOperation(AiAssistOperation.commitMessage),
      'gemini-4-neon-high',
    );
    final cached = discoveredModelsForAgentType(settings, AgentType.agy);
    expect(cached.single.id, 'gemini-4-neon-high');
    expect(cached.single.label, 'Gemini Neon (High)');
    expect(
      managedAgentCommandPreview(AgentType.agy, const <String, Object?>{
        'model': saved,
      }),
      'agy --model gemini-4-neon-high',
    );
  });

  test(
    'generates commit message with agy using its configured model',
    () async {
      final git = FakeGitBackend()
        ..gitRepositoryStateResult = const GitRepositoryState(
          branch: 'feature/ai-assist',
        )
        ..gitStatusResult = const GitStatusResult(
          entries: <GitChangeEntry>[
            GitChangeEntry(
              path: 'lib/foo.dart',
              area: .staged,
              status: .modified,
              added: 2,
              removed: 1,
            ),
          ],
        )
        ..gitDiffResult = const GitDiffResult(
          files: <GitDiffFile>[
            GitDiffFile(
              path: 'lib/foo.dart',
              area: .staged,
              status: .modified,
              lines: <GitDiffLine>[GitDiffLine.addition('+new line')],
            ),
          ],
        );
      final runner = _FakeProcessRunner(stdout: 'feat: add ai assist\n');
      final service = CliAiAssistService(
        gitBackend: git,
        processRunner: runner,
      );

      final result = await service.generate(
        const AiAssistRequest(
          operation: .commitMessage,
          workspacePath: '/repo',
          settings: AiAssistSettings(agent: 'agy'),
        ),
      );

      expect(result.text, 'feat: add ai assist');
      expect(runner.executable, 'agy');
      expect(runner.arguments, contains('--sandbox'));
      expect(runner.arguments, isNot(contains('--print')));
      expect(runner.arguments, isNot(contains('--model')));
      expect(runner.stdinText, contains('feature/ai-assist'));
      expect(runner.stdinClosed, isTrue);
    },
  );

  test('passes an explicit agy model id unchanged', () async {
    final git = FakeGitBackend()
      ..gitRepositoryStateResult = const GitRepositoryState(
        branch: 'feature/ai-assist',
      )
      ..gitStatusResult = const GitStatusResult(
        entries: <GitChangeEntry>[
          GitChangeEntry(
            path: 'lib/foo.dart',
            area: .staged,
            status: .modified,
          ),
        ],
      );
    final runner = _FakeProcessRunner(stdout: 'feat: add ai assist\n');
    final service = CliAiAssistService(gitBackend: git, processRunner: runner);

    await service.generate(
      const AiAssistRequest(
        operation: .commitMessage,
        workspacePath: '/repo',
        settings: AiAssistSettings(
          agent: 'agy',
          selectedModelByAgent: <String, String>{'agy': 'gemini-3.1-pro-low'},
        ),
      ),
    );

    expect(
      runner.arguments,
      containsAll(<String>['--model', 'gemini-3.1-pro-low']),
    );
  });

  test('discovers dynamic models through the agent CLI', () async {
    final runner = _FakeProcessRunner(
      stdout: '''
gemini-3.6-flash-high
gemini-3.1-pro-low
''',
    );
    final service = CliAiAssistModelDiscoveryService(processRunner: runner);

    final result = await service.discover(AgentType.agy);

    expect(result.success, isTrue);
    expect(result.defaultModelId, isNull);
    expect(result.models.map((model) => model.id), <String>[
      'gemini-3.6-flash-high',
      'gemini-3.1-pro-low',
    ]);
    expect(runner.executable, 'agy');
    expect(runner.arguments, <String>['models']);
  });

  test('discovers dynamic models with resolved command environment', () async {
    final runner = _FakeProcessRunner(stdout: 'gemini-3.6-flash-high\n');
    final service = CliAiAssistModelDiscoveryService(
      processRunner: runner,
      commandEnvironmentResolver: const _FakeCommandEnvironmentResolver(
        value: <String, String>{'PATH': '/shell/bin:/usr/bin'},
      ),
    );

    await service.discover(AgentType.agy);

    expect(runner.environment, containsPair('PATH', '/shell/bin:/usr/bin'));
  });
}
