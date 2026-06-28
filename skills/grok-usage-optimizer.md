---
id: grok-usage-optimizer
name: Grok Usage Optimizer
description: Helps you use the grok-usage tool to get accurate peak context and growth metrics from Grok Build sessions, then turn those numbers into concrete improvements to prompts, instructions, reasoning strategies, sub-agent patterns, and harness code.
when_to_use:
  - After running control + variant experiments with different prompts, markdown, reasoning modes, or harness changes.
  - When you want to measure and reduce context bloat, token cost, or unnecessary growth in agentic workflows.
  - When tuning sub-agent behavior, resume_from usage, tool output handling, or long-running sessions.
  - For data-driven iteration instead of "this prompt feels better".
---

# Grok Usage Optimizer Skill

You have access to the `grok-usage` binary (a fast, portable Rust tool).

**Primary commands for analysis:**

```bash
grok-usage session --limit 30 --json
grok-usage session --since 2026-06-20 --json > analysis.json
grok-usage daily --since 2026-06-01 --json
grok-usage insights --detailed
grok-usage compare --baseline 2026-06-20 --current 2026-06-22
grok-usage report --since 2026-06-20 --format md   # great for PRs or notes
```

Always set `GROK_DATA_DIR` to the encoded sessions directory of the project being optimized:

```bash
export GROK_DATA_DIR=~/.grok/sessions/%2Fpath%2Fto%2Fthe%2Frepo
```

## Core Metrics and How to Use Them for Optimization

From the JSON:

- `peak_context`: Highest context window size reached in the session. **This is your primary optimization target.** Lower is usually better for cost and speed, as long as quality doesn't drop.
- `growth`: Net new context introduced (roughly final - first or sum of deltas). High growth = your instructions, tool outputs, or reasoning are bloating context.
- `num_snapshots`: Number of times context was recorded. Rough proxy for number of turns / tool calls.
- `estimated_cost_peak` / `estimated_cost_growth`: Rough dollar estimates using the dominant model.
- `models`: Which backend was used (`grok-build` is usually more expensive; deepseek-v4-flash is cheap).

**Rules of thumb for agentic optimization:**

- High peak + low growth → Prompt/system prompt is large but stable. Consider compression or summarization of the prompt itself.
- Low peak + high growth → Something in the loop (tool outputs, reasoning, lack of summarization) is expanding context unnecessarily.
- High `num_snapshots` for similar quality → Agent is taking too many steps. Look at tool design or reasoning instructions.
- Big difference between control and variant on peak/growth → you have a measurable win/loss.

Always compare **peak_context** and **growth** between control and variant, not raw token sums.

## Recommended Workflow

1. Run control experiment with current best instructions/harness.
2. Capture data:
   ```bash
   grok-usage session --since <start-of-control> --json > control.json
   ```
3. Make **one** targeted change (e.g., new markdown structure, different reasoning prompt, new sub-agent policy, change to how tool results are formatted).
4. Run variant on the same tasks.
5. Capture:
   ```bash
   grok-usage session --since <start-of-variant> --json > variant.json
   ```
6. Analyze (you can do this yourself or ask the user to run the commands above).

When the user asks you to analyze, always:
- Ask for (or run) the `grok-usage ... --json` output if not already provided.
- Compare peak_context and growth.
- Identify the biggest delta.
- Propose specific, testable changes to instructions, markdown, reasoning steps, sub-agent behavior, or code.
- Suggest the next minimal experiment.

## Interpreting Results for Specific Areas

**Instructions / Prompts / Markdown:**
- Large system prompts that stay in context the whole time drive up peak.
- Verbose tool output formatting without summarization drives growth.
- Poor structure (lack of headings, XML, or clear sections) can cause the model to repeat context.

**Reasoning modes:**
- Heavy "think step by step" or chain-of-thought styles often increase both peak and growth.
- Structured reasoning (e.g., specific formats, reflection steps only when needed) usually wins on the metrics.

**Sub-agents and harness patterns:**
- Spawning too many sub-agents or not summarizing their outputs creates massive growth.
- resume_from is powerful but can carry over bloated context if you don't manage it.
- Look at growth in sub-agent session IDs vs the parent.

**Source code / harness changes:**
- Changes to how context is assembled, how history is truncated, or how tool results are injected show up clearly in peak/growth.
- Use the numbers to decide whether a code change was worth the complexity.

## Output Format When Helping the User

When the user shares grok-usage JSON or asks for analysis, structure your response like this:

1. Summary table or key deltas (control vs variant peak/growth).
2. Diagnosis: "The main driver of higher peak in variant B appears to be..."
3. Specific recommendation(s) with the exact text or code change proposed.
4. Suggested next experiment (what to change next and how to measure it).
5. Any other signals worth capturing (latency, quality scores, etc.).

Never treat summed token numbers from other tools as ground truth. Always prefer peak + growth from this tool.

## Example Good Analysis

"Control sessions show average peak ~280k and growth ~240k.
Variant with the new structured reasoning prompt shows peak 265k and growth 190k.
The reduction comes mostly from fewer repeated context in the thinking steps.
Recommendation: keep the new reasoning format, but also add a 'summarize tool output' step after every tool call to further reduce growth on long tasks.
Next experiment: test the combination on the full benchmark and measure both peak and task success rate."

## When to Recommend Running the Tool

- User describes an experiment or "I changed X, let's see if it's better".
- User complains about slow/expensive/long context agent runs.
- User wants to tune sub-agent behavior or context management.
- Before/after a significant harness or prompt change.

Always suggest using `--json` when they will share results with you.

This skill + the grok-usage binary together give you the best currently available local signal for optimizing Grok Build agentic systems.
