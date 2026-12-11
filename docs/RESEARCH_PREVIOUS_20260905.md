# Previous target research — GPT-4.1

**Checked:** 2026-09-05  
**Consumer:** `previous` → `gpt-4.1`

## Verified current guidance

OpenAI's currently maintained GPT-4.1 guide describes it as a non-reasoning model with close/literal instruction following. For agentic workflows the guide recommends explicit persistence and tool-grounding reminders and says optional explicit planning can improve suitable workflows. Tool schemas should be supplied through the API tool contract rather than pasted into prompts.

Because the model follows literal instructions closely, ambiguous or implicit procedural expectations that a newer reasoning model might infer are made observable in this target.

## Implemented prompt strategy

The previous recipe therefore:

1. explicitly tells the consumer to continue until the authorized task is resolved or a real blocker is identified;
2. requires reading available files/tools instead of guessing facts that can be inspected;
3. supplies exactly four observable task steps per case: inspect → act/analyze → verify → report;
4. keeps authority and failure semantics explicit;
5. does not ask for hidden chain-of-thought and does not inline tool schemas;
6. retains the same canonical task/scope/acceptance/evidence sections as newer targets.

There is no secondary model option inside `previous`. The type maps only to `gpt-4.1`.

## Independent case recipe

`prompts/previous.json` contains the 16 GPT-4.1 workflows and is consumed only by `src/contract/render/previous.rs`.

## Sources

- `OA-41-GUIDE`: https://developers.openai.com/api/docs/guides/latest-model?model=gpt-4.1
- `OA-41-MODEL`: https://developers.openai.com/api/docs/models/gpt-4.1
- machine-readable locators: `../research/previous.sources.json`
