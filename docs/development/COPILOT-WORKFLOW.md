# FileFlow — VS Code and GitHub Copilot Pro Workflow

This document defines the credit-conscious workflow for building FileFlow with VS Code and the GitHub Copilot extension.

## 1. Development goals

- Preserve the existing repository and the initial UI in `design/`.
- Build incrementally; do not ask an agent to generate the entire platform at once.
- Invest in shared foundations so each new task reuses existing code.
- Keep the first release non-AI. AI tasks are outside the initial release scope.
- Measure actual performance rather than optimising based on guesses.

## 2. VS Code setup

1. Open the existing repository folder in VS Code.
2. Install or update the official GitHub Copilot and GitHub Copilot Chat extensions.
3. Sign in with the GitHub account that has Copilot Pro.
4. Open Copilot Chat from the VS Code activity bar.
5. Enable repository custom instructions and verify that `.github/copilot-instructions.md` is detected.
6. Use the prompt files under `.github/prompts/` for repeatable tasks.
7. Use path-specific instructions under `.github/instructions/` for frontend, Rust, and test files.
8. Keep secrets in local environment configuration or the deployment secret manager; never commit them.

VS Code labels and Copilot capabilities can change. Confirm available models, modes, and usage in the current extension UI and GitHub Copilot settings.

## 3. Choose the lightest suitable interaction

| Work | Preferred method |
|---|---|
| Small completion or repetitive syntax | Inline suggestions |
| Explain a function or a compiler error | Chat with selected code or exact error |
| One-file, clearly scoped change | Edit/Chat |
| New multi-file feature | Inspect and plan first; then a bounded Agent task |
| Bug diagnosis | Read-only investigation followed by a narrow fix |
| Code review | Review prompt; do not ask for automatic rewrites |
| Large refactor | Split into independently testable stages |

Do not select a more expensive model or agent mode for a task that a simple completion or focused chat can solve. Compare the model's displayed multiplier/usage information before choosing.

## 4. Credit-efficient task cycle

For each feature:

1. **Define acceptance criteria.** Describe what the user should be able to do and what must remain unchanged.
2. **Inspect.** Use `inspect-fileflow-project` for unfamiliar or multi-file work. Keep this stage read-only.
3. **Plan.** Ask for the files to change, reuse opportunities, tests, and risks. Agree on the smallest plan.
4. **Implement.** Use `implement-fileflow-feature` with one bounded task. Avoid bundling unrelated features.
5. **Verify.** Run focused tests, formatter, linter, and manual checks available in the repository.
6. **Review.** Use `review-fileflow-changes` for actionable issues; avoid asking for a full rewrite.
7. **Commit.** Inspect `git diff`, remove unrelated edits, and commit a working increment.
8. **Record.** Update documentation only when architecture, commands, or decisions genuinely change.

## 5. Avoid unnecessary usage

- Do not paste the entire repository into chat; reference relevant files and let the workspace context provide them.
- Do not repeat project context already present in repository instructions.
- Do not ask "build FileFlow" or "optimise everything". Request one outcome at a time.
- Do not ask the agent to inspect, implement, test, document, and refactor unrelated areas in one task.
- Do not repeatedly regenerate a solution. Provide the exact error, failing test, expected behaviour, and relevant file.
- Do not request a full-file rewrite for a small change.
- Use inline suggestions for predictable boilerplate and simple edits.
- Stop the agent when it begins changing unrelated files; inspect the diff and narrow the task.
- Keep prompts concise but include acceptance criteria and constraints.

## 6. Suggested model selection

Use the fastest/lowest-usage model that reliably handles the task. Reserve higher-capability models for difficult architecture, complex debugging, security-sensitive reviews, or multi-module reasoning. Check the model picker and usage multiplier in VS Code because model availability and pricing can change.

## 7. Monitor Copilot usage

- Check the Copilot usage/billing page periodically.
- Review premium-request or AI-credit usage as displayed for the current plan.
- Do not assume every model or mode has the same multiplier.
- Set personal usage alerts or limits if the account UI offers them.
- Keep a lightweight note of which types of tasks consume disproportionate usage.

This workflow does not promise a fixed number of requests or credits. Actual usage depends on the plan terms, model, mode, context, and current GitHub billing rules.

## 8. FileFlow engineering sequence

Build in small verified milestones:

1. Inspect and preserve the existing design.
2. Document the current architecture and deployment assumptions.
3. Establish frontend conventions and basic tests.
4. Define API contracts and data models before implementation.
5. Add authentication and authorization.
6. Add private object storage and direct/resumable uploads.
7. Define job states, queue boundaries, and cleanup rules.
8. Build a reusable processor contract and task registry.
9. Implement a small set of non-AI processors and test them.
10. Add payment verification and download authorization.
11. Build the visual workflow editor on top of the same processors.
12. Add production monitoring, limits, and operational checks.

Do not implement all milestones in one Copilot session. Confirm the real hosting limits and supported runtime before committing to a deployment architecture.

## 9. Definition of done

A feature is done only when:
- acceptance criteria are met;
- existing behaviour is preserved;
- code is reusable and no obvious duplicate was introduced;
- relevant tests and checks have actually run;
- security and resource limits are considered;
- the diff contains only intended changes;
- failures and unverified items are documented.
