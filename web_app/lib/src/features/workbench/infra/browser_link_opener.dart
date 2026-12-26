import 'package:web/web.dart' as web;

/// Opens the page in a new browser tab that cannot reach back into this one.
void openInNewTab(Uri link) =>
    web.window.open('$link', '_blank', 'noopener,noreferrer');
