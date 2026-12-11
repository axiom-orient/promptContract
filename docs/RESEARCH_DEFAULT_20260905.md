# Default target research — GPT-5.6 Sol

**Checked:** 2026-09-05  
**Consumer:** `default` → `gpt-5.6-sol`

## Verified current facts

OpenAI documents `gpt-5.6` as an alias that routes to `gpt-5.6-sol`. Current GPT-5.6 guidance says the model better infers user intent, so prompts often do not need to prescribe every step; domain context, hard constraints, approval boundaries and success criteria remain important.

The current guide specifically recommends leaner prompts: state instructions once, expose only relevant tools, and keep examples/style guidance only when they encode a requirement or correct an evaluated gap. OpenAI reports directional internal coding-agent improvements from leaner configurations, but explicitly says to validate on representative application tasks.

For difficult/pro execution the guide retains the same outcome-focused shape: goal, relevant context, constraints, required evidence, success criteria and output format. Tool orchestration should be task-specific; multiple calls alone are not a reason to force programmatic tool execution.

## Implemented prompt strategy

The default recipe therefore:

1. states goal/authority/evidence once instead of repeating legacy scaffolding;
2. uses short case-specific outcome constraints rather than an imposed universal workflow;
3. lets the model choose implementation tactics unless the canonical contract requires an exact procedure;
4. keeps approval boundaries compact and external to the model target;
5. requires evidence proportional to task risk and preserves explicit unknowns/failures;
6. never enables PTC, multi-agent behavior or tools merely because the model supports them.

## Independent case recipe

`prompts/default.json` contains 16 independent GPT-5.6-oriented case foci and is consumed only by `src/contract/render/default.rs`.

## Sources

- `OA-56-GUIDE`: https://developers.openai.com/api/docs/guides/latest-model?model=gpt-5.6
- `OA-56-MODEL`: https://developers.openai.com/api/docs/models/gpt-5.6-sol
- machine-readable locators: `../research/default.sources.json`
