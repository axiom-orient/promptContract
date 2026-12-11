#!/usr/bin/env python3
"""Check the published stage catalog, decision paths, and mental-model references."""
from __future__ import annotations

import re
import sys

from static_verify import ROOT, load_json, validate_schema


def main() -> int:
    program = load_json("prompts/stage-program.json")
    validate_schema(program, load_json("schemas/stage-program.schema.json"))

    stages = {stage["id"]: stage for stage in program["stages"]}
    assert len(stages) == len(program["stages"]), "duplicate stage ID"
    assert set(stages) == {
        "discover", "diagnose", "probe", "design", "build", "verify", "release", "operate",
    }
    registry = (ROOT / "src/mental_models.rs").read_text(encoding="utf-8")
    model_ids = set(re.findall(r'\bid: "([a-z0-9-]+)"', registry))
    choices = {}
    for stage_id, stage in stages.items():
        hint_ids = [hint["id"] for hint in stage["mentalModelHints"]]
        assert len(set(hint_ids)) == len(hint_ids), f"{stage_id} has duplicate model hints"
        assert set(hint_ids) <= model_ids, f"{stage_id} has unknown model hints"
        choices[stage_id] = {transition["stageId"] for transition in stage["transitions"]}
        assert choices[stage_id] <= stages.keys() | {None}, f"{stage_id} has unknown next work"
        assert None in choices[stage_id], f"{stage_id} is missing an exit or hold condition"

    assert {stage["id"] for stage in stages.values() if stage["authorityRequirement"] == "external_side_effect"} == {"release"}
    assert stages["verify"]["authorityRequirement"] == "read_only"
    paths = [
        ("discover", "probe", "discover"),
        ("discover", "design", "build", None),
        ("operate", "diagnose", "build", "verify", "build"),
        ("verify", "release", "operate"),
    ]
    for path in paths:
        for current, next_stage in zip(path, path[1:]):
            assert next_stage in choices[current], f"expected path {current} → {next_stage}"

    print(f"PASS stage program: {len(stages)} entry points, conditional exits, loops, authority, and registered mental models")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, KeyError, TypeError, ValueError) as error:
        print(f"FAIL stage program: {error}", file=sys.stderr)
        raise SystemExit(1)
