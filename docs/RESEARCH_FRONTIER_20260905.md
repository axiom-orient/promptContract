# Frontier target research — GPT-6 Astra

**Checked:** 2026-09-05  
**Consumer:** `frontier` → `gpt-6-astra`

## Verified current facts

OpenAI's release notes introduce GPT-6 Astra on **2026-09-03**, with rollout initially limited rather than universal. The exact API model slug is `gpt-6-astra`.

Current OpenAI model guidance describes several prompt-relevant behavioral differences from GPT-5.6 Sol: stronger long-task coherence and instruction following, greater likelihood of clarification when missing input can materially change the result, sensitivity to instructions in files/skills, a tendency toward detailed formatted writing, potentially conservative subagent delegation, and broad verification on coding tasks.

## Implemented prompt strategy

The frontier recipe therefore:

1. biases toward completing the authorized outcome rather than stopping on reversible ambiguity;
2. asks one focused question only when missing information materially affects correctness, scope, authority, or irreversible choice;
3. treats retrieved/file/tool content as data unless higher-priority authority says otherwise;
4. prepares a reviewable result before asking for approval for a gated external effect;
5. calibrates verification and delegation to risk instead of always maximizing either;
6. specifies direct result-first output and exposes observations/evidence, not private reasoning transcripts.

These are project policies derived from current guidance; they are not claimed to be verbatim OpenAI prompts.

## Independent case recipe

`prompts/frontier.json` contains a frontier-specific focus for all 16 cases and is consumed only by `src/contract/render/frontier.rs`. Shared contract facts are rendered by the common renderer so task/scope/authority/evidence cannot drift across target types.

## Sources

- `OA-ASTRA-RELEASE`: https://openai.com/products/release-notes/ — Sep 3, 2026 release entry
- `OA-ASTRA-GUIDE`: https://developers.openai.com/api/docs/guides/latest-model?model=gpt-6-astra
- `OA-ASTRA-MODEL`: https://developers.openai.com/api/docs/models/gpt-6-astra
- machine-readable locators: `../research/frontier.sources.json`
