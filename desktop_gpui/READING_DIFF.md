# Reading a branch comparison

Open a branch comparison and select a file with a complete text patch.
Choose **AI Reading Diff**, check the agent and model, then choose **Send diff**.
The configured agent receives the selected patch in numbered chunks and the
Reading Diff instructions. A rejected plan may trigger one correction per chunk.
Codex, Claude and Pi use their native CLIs. A matching Alera CLI and a running
Host with AI Assist enabled are required.

**Original diff** restores the comparison. **Reading diff** recalls the result.
**Clear** discards it. Changing files or closing the tab cancels pending work.
The projection is read-only and is never used for Git operations.
