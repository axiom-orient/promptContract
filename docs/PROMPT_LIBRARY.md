# Prompt library

promptContract automatically saves every successful provider compilation from
the loopback UI. The saved record is the generated Markdown prompt plus its
validated contract, provider metadata, recorded development work stage, timestamps, and use
count.

## User flow

1. Start in general mode or select the development work that matches the evidence.
2. Describe the outcome, evidence, and scope in the chat.
3. Answer one provider clarification question when necessary.
4. The compiled prompt is saved automatically.
5. Search the library, filter by stage, and click a record to reuse it.

Selecting a stage attaches the current canonical context to the next provider request. Verify frames the work as a read-only judgment. Release uses the explicit approval field to set external_side_effect for the stated scope. Without that setting, the server rejects the request before the provider call.

## Storage contract

The file is:

    PROMPT_CONTRACT_LIBRARY_HOME/prompts.json

If the variable is unset, the server uses:

    $XDG_DATA_HOME/prompt-contract/prompts.json
    $HOME/.local/share/prompt-contract/prompts.json

The file follows schemas/prompt-library.schema.json and is written by
temporary-file plus atomic rename. A malformed or unavailable library is an
explicit HTTP error; the server does not silently discard a generated prompt.

Limits:

- schema version: 1
- maximum records: 200
- maximum search results: 100
- maximum prompt size: 512 KiB
- exact duplicate prompt within the same stage: update useCount

The library is local product state, not a repository input or package artifact.
scripts/clean.sh does not delete it.

## HTTP contract

| Method | Path | Meaning |
| --- | --- | --- |
| GET | /api/stages | Return the version 2 development work catalog |
| GET | /api/stages/Gx/context | Return one stage and its exact provider context |
| GET | /api/prompts?query=&stage= | Search and filter saved records |
| POST | /api/draft | Compile through the provider and auto-save only a successful result |

POST /api/draft returns a library reference for compiled results. Questions and
provider failures are never saved. A library write failure returns
PROMPT_LIBRARY_UNAVAILABLE and the compilation is not reported as a successful
saved result.

## Ownership

- src/stage_program.rs owns current stage identity, outcome conditions, and context.
- src/library.rs owns file format, bounds, deduplication, and atomic publish.
- src/ui.rs owns HTTP routing and provider-result-to-library transition.
- ui/app.js owns rendering, search input, stage selection, and reuse clicks.

The browser reads stage definitions and changes the selected work only for the next conversation. Saved labels record the stage at generation time. Opening a record whose stage is absent from the catalog displays the stored prompt and uses general mode.

## Output profile provenance

Each new drafted record stores optional `rendering` metadata from the server's
compiler. It participates in deduplication with the prompt and stage. Older records
without it remain unknown, not retroactively labeled Astra. UI selection restores
recorded target/case when known and clears the old conversation. Changing controls
alone never relabels the visible result. Provider-free rerendering is explicitly
unsaved; copying/downloading that result does not add a library entry.
