# Retry mapped inputs across output pages

Status: completed (focused offline checks, 2026-12-17)

- Preserve per-input budgets, original payloads, attempt numbers and token rotation.
- Collect new pages during backoff and submit retries when due, including during an idle poll.
- Cover combined and split pages, duplicate outputs and overall deadlines with mock tests.
- Update the retry example and parity documentation.

[Evidence](knowledge.md) and [sources](references.md).
