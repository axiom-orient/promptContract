Agent development references checked on 2026-12-11

For a source-only review, begin with the named files and symbols. Read their matching functions and test assertions in one bounded batch when possible. Keep command output limited to relevant matches and nearby lines. If an exact path and its positive and negative cases are established, return the verdict in the next response. Identify any remaining unknown. Use a focused follow-up for a missing link or contradiction.

When explaining retries, identify the initial attempt, the additional retries or corrections, and the maximum total attempts. Cite the actual loop bound and retry condition. Report observed counts separately from those limits.

Apply the references below only to decisions in scope. For a changing API used in a design or implementation, compare the installed version with its official documentation and record the URL, version and access date. Mark a claim [UNVERIFIED] when the authorized evidence cannot establish it.

- Tool calls. OpenAI Agents Python v0.27.0 added call IDs to realtime tool events and optional tracing support. On a matching runtime, correlate the observed call and result by ID. Check the installed SDK before choosing a tracing API. [Release notes](https://github.com/openai/openai-agents-python/releases/tag/v0.27.0)
- Approval and recovery. For tools that change external state, bind the decision to its pending action. After interruption, reconcile the effect with its destination before replay if the destination cannot guarantee idempotency. [OpenAI Agents SDK approvals](https://openai.github.io/openai-agents-python/human_in_the_loop/)
- MCP. Determine the protocol revision supported by the actual client and server before choosing discovery or negotiation behavior. [MCP versioning](https://modelcontextprotocol.io/specification/versioning)
- Evaluation. Define an observable end state and check it independently of the agent's final answer. Use the tool trace to explain a failure. Repeat trials when estimating reliability. [Anthropic agent evaluations](https://www.anthropic.com/research/demystifying-evals-for-ai-agents)
