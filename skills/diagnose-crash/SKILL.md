---
name: diagnose-crash
description: Analyze Linux systemd-coredump crash events using coredumpctl and gdb to produce a concise root-cause summary.
---

# Crash Diagnosis Workflow

When invoked by `space-tether-crash` or directly by a user with a crashing process PID or executable name:

1. **Inspect crash metadata (read-only):**
   ```bash
   coredumpctl info <PID>
   ```
2. **Extract stack trace without interactive prompts:**
   ```bash
   coredumpctl debug <PID> --debugger-arguments="-batch -ex 'thread apply all bt'"
   ```
   Or if using an extracted core file:
   ```bash
   gdb -batch -ex "bt" <binary> <corefile>
   ```
3. **Summarize findings clearly:**
   - Crashing binary, signal (e.g., `SIGSEGV`, `SIGABRT`), and faulting thread/frame.
   - Likely root cause and relevant source file/line if debug symbols are present.
   - Actionable next steps or candidate patch—**do not edit files or restart services without explicit user approval** when triggered automatically.
