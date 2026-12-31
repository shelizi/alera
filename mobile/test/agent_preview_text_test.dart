import 'package:alera_shared/agent_preview_text.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('shows line break markers of a startup command as line breaks', () {
    expect(agentPreviewText('one<LF><LF>two<TAB>three'), 'one\ntwo three');
    expect(agentPreviewText('one ⏎  ⏎ two'), 'one\ntwo');
  });

  test('drops Markdown marks and keeps the words', () {
    expect(
      agentPreviewText('## Result\n> **失敗／未確認：**關閉\n多一個提交 `0b350e039`'),
      'Result\n失敗／未確認：關閉\n多一個提交 0b350e039',
    );
    expect(agentPreviewText('see [the log](https://x.test/a)'), 'see the log');
    expect(agentPreviewText('```dart\na ** b;\n```'), 'a ** b;');
    expect(agentPreviewText('**cut short `open'), 'cut short open');
  });

  test('leaves code, file patterns and identifiers as they are', () {
    for (final text in const [
      'src/**/*.dart and lib/**/*.g.dart',
      '2 ** 8 is more than a_b_c',
      '__pycache__ stays, x >= 1',
    ]) {
      expect(agentPreviewText(text), text);
    }
    expect(agentPreviewText('run `a **b** [c](d)`'), 'run a **b** [c](d)');
  });
}
