import 'package:alera_mobile/src/features/workbench/presentation/mobile_current_scope_guard.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

class _GuardProbe extends StatefulWidget {
  const _GuardProbe({required this.isCurrent, required this.onScopeLost});

  final bool Function() isCurrent;
  final VoidCallback onScopeLost;

  @override
  State<_GuardProbe> createState() => _GuardProbeState();
}

class _GuardProbeState extends State<_GuardProbe>
    with MobileCurrentScopeGuard<_GuardProbe> {
  @override
  void initState() {
    super.initState();
    watchCurrentScope(
      isCurrent: widget.isCurrent,
      onScopeLost: () => setState(widget.onScopeLost),
    );
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}

void main() {
  testWidgets('retires once after scope loss and stays retired on return', (
    tester,
  ) async {
    var isCurrent = true;
    var currentChecks = 0;
    bool checkCurrent() {
      currentChecks++;
      return isCurrent;
    }

    var clears = 0;
    await tester.pumpWidget(
      _GuardProbe(isCurrent: checkCurrent, onScopeLost: () => clears++),
    );

    isCurrent = false;
    await tester.pump(const Duration(milliseconds: 399));
    expect(currentChecks, 0);
    expect(clears, 0);
    await tester.pump(const Duration(milliseconds: 1));
    expect(currentChecks, 1);
    expect(clears, 1);

    isCurrent = true;
    await tester.pump(const Duration(seconds: 1));
    expect(currentChecks, 1);
    expect(clears, 1);
  });

  testWidgets('does not check the scope after dispose', (tester) async {
    var isCurrent = false;
    var currentChecks = 0;
    var clears = 0;
    await tester.pumpWidget(
      _GuardProbe(
        isCurrent: () {
          currentChecks++;
          return isCurrent;
        },
        onScopeLost: () => clears++,
      ),
    );
    await tester.pump(const Duration(milliseconds: 399));
    await tester.pumpWidget(const SizedBox.shrink());

    await tester.pump(const Duration(seconds: 1));
    expect(currentChecks, 0);
    expect(clears, 0);
  });
}
