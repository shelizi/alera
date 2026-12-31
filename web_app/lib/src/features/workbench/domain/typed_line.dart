/// Whether a line is typed into a terminal and not sent, after [data] went to
/// it. [was] is the answer before.
bool lineTyped(bool was, String data) {
  // A paste arrives bracketed. Other escape sequences are arrows, focus and
  // mouse reports, which type nothing.
  if (data.startsWith('\x1b')) return was || data.startsWith('\x1b[200~');
  // Enter, Ctrl+C, Ctrl+D and Ctrl+U leave nothing behind.
  return !const ['\r', '\x03', '\x04', '\x15'].any(data.endsWith);
}
