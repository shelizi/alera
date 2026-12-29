import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('the lead settings are translated with their placeholders', () {
    const keys = <String>[
      'Review',
      'Your server is too old for the lead settings. Update it to synchronize them. Everything else is still synchronized.',
      'Update the Runtime Host to synchronize the lead settings. Everything else is still synchronized.',
      'Lead And Group Chat',
      'The name, instructions, picture, pin and Agent of the lead and the settings of the group chat. Conversations, memory, folders and sign-ins stay on this computer.',
      'This computer has no lead yet, so only the settings of the group chat are compared.',
      'Everything is the same on both sides.',
      'Only these settings change. A running answer ends first, and the lead reads new instructions with your next message.',
      'Saved on this computer and on your server.',
      'Saved on this computer.',
      'Saved on this computer. The upload did not finish, so retry it.',
      'Saved on this computer, but another computer uploaded first. Review the changes again.',
      'Nothing is on the server yet.',
      'Version {revision} from {device}',
      'This is an older version.',
      'Not On The Server',
      'Replace The Instructions On This Computer',
      'Let The Lead Start Workers Without Asking',
      'It was not uploaded yet.',
      'Changed on this computer.',
      'Changed on another computer.',
      'Both sides differ. Choose what to keep.',
      'Keep This Computer',
      'Do Not Upload',
      'Use The Server',
      'Lead Name',
      'Lead Instructions',
      'Picture',
      'Pinned',
      'Agent, Model And Effort',
      'Ask Before Starting Workers',
      'Undo Send',
      'Live Replies',
      'Automatic Turns A Day',
      'Automatic Checks',
      'Default Model',
      'Default Instructions',
      'Automatic',
      'On',
      'Off',
      'Keep The Cache Alive',
      'Stop after {hours} hours without you',
      'Check silent Agents after {minutes} minutes',
      '{minutes} minutes',
      'Each computer counts on its own, so two computers use twice as much.',
      '{agent} is not installed on this computer. The choice is kept, and the lead goes on with {current}.',
      '{agent} does not offer {model} on this computer and uses its default model.',
      'Used for the next new conversation. Now in use: {current}. Change it beside Send.',
      'Line {line} may hold a key or a password: {text}',
      'Line {line} has an address with a password: {text}',
      'Line {line} names a folder of this computer: {text}',
      'Text To Upload',
      'Your server and its backups can read this text.',
      'The text changed. Check it before you go on.',
      'Check The Text',
      'These instructions were only a note on this computer so far. Uploading them also gives them to the Agent.',
      'Upload These Instructions',
      'The settings changed in the meantime. Review them again.',
      'The settings on this computer changed. Review them again.',
      'The settings changed. Review them again.',
      'Finish the current account operation first.',
      'The shared lead settings have something this version does not know. Update Alera on this computer.',
    ];
    final placeholder = RegExp(r'\{\w+\}');
    Set<String?> names(String text) =>
        placeholder.allMatches(text).map((match) => match[0]).toSet();
    for (final locale in const [
      Locale('zh', 'TW'),
      Locale('zh', 'CN'),
      Locale('ja', 'JP'),
    ]) {
      for (final key in keys) {
        final text = AleraLocalizations(locale).translate(key);
        expect(text, isNot(key), reason: '$locale: $key');
        expect(names(text), names(key), reason: '$locale: $key');
      }
    }
  });
}
