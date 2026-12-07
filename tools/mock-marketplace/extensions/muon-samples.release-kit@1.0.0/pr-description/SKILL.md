---
name: pr-description
description: Write a pull request title and description from the branch's commits and diff.
when_to_use: When the user asks for a PR description, a PR title or a summary to review.
---

# Pull request description

1. Read the commits and the diff against the default branch.
2. Title: under 70 characters, imperative, about the outcome ("Let people sign in with a passkey").
3. Body, short:
   - **Why**: the problem, in one or two sentences.
   - **What changed**: the few changes a reviewer should know about, with `path:line` where it helps.
   - **How to check it**: the commands or steps that show it works.
   - **Risks**: anything a reviewer should look at twice; leave the section out when there are none.
4. Show the title and body in the reply. Don't open the pull request unless the user asks.
