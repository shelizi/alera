# Reading a Git diff and AI Code Review

Select **All changes** or an individual file in a branch comparison or Git Graph commit comparison, or expand a Source Control file diff into the center pane. Committed comparisons load the complete immutable unified diff (up to 4 MiB) for either all changed files or the selected file. Source Control working-tree diffs remain single-file text patches.

Choose **AI Reading Diff** or **AI Code Review**, check the scope, agent and model, then choose **Send diff** or **Run review**. The configured agent receives the numbered diff chunks, instructions, and the active UI language (`en`, `zh-TW`, `zh-CN`, `ja`) so summaries and review findings are written in the currently selected language. A rejected plan or review response may trigger one correction per chunk. Codex, Claude, Copilot, Pi and Grok Build use their read-only native CLIs. A matching Alera CLI and a running Host with AI Assist enabled are required.

**Original diff** restores the comparison. **Reading diff** or **Code review** recalls the result. **Clear** discards it. Changing files or closing the tab cancels pending work. Both outputs are read-only and are never used for Git operations.
