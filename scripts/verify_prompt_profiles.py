#!/usr/bin/env python3
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT=Path(__file__).resolve().parents[1]
try:
    import jsonschema
except ImportError:
    print('NOT_RUN profile verification: python jsonschema unavailable', file=sys.stderr)
    raise SystemExit(77)

def load(rel): return json.loads((ROOT/rel).read_text())
def validate(value, schema): jsonschema.Draft202012Validator(schema).validate(value)


def verify_runtime(binary, models, case_ids, contract):
    agent_notes = (ROOT / 'research/agent-development.md').read_text().strip()
    binary = binary.resolve(strict=True)
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise ValueError(f'compiler binary is not executable: {binary}')

    authority = contract['authority']
    required_text = [
        f'Authority: {authority["maximum_level"]}',
        *authority['allowed_actions'],
        *authority['prohibited_actions'],
        *authority['required_approvals'],
        *contract['source_of_truth'],
        *contract['verification'],
    ]
    for target, model in models.items():
        for case in case_ids:
            label = f'{target}/{case}'
            options = {'target': {'type': target}, 'case': case}
            payload = json.dumps({'contract': contract, 'promptOptions': options}, ensure_ascii=False)
            outcomes = []
            for _ in range(2):
                completed = subprocess.run(
                    [str(binary), 'compile', '--json', '-'],
                    input=payload, capture_output=True, encoding='utf-8', timeout=30,
                )
                if completed.returncode != 0:
                    raise ValueError(f'{label}: compiler exited {completed.returncode}: {completed.stderr.strip()}')
                outcome = json.loads(completed.stdout)
                if not isinstance(outcome, dict) or outcome.get('status') != 'valid':
                    raise ValueError(f'{label}: compiler did not return a valid outcome')
                outcomes.append(outcome)
            if outcomes[0] != outcomes[1]:
                raise ValueError(f'{label}: compiler output changed between runs')

            rendering = outcomes[0].get('metadata', {}).get('rendering', {})
            if (rendering.get('target') != options['target']
                    or rendering.get('model') != model
                    or rendering.get('resolvedCase') != case):
                raise ValueError(f'{label}: compiler returned mismatched rendering metadata')
            prompt = outcomes[0].get('prompt')
            if not isinstance(prompt, str) or any(text not in prompt for text in required_text):
                raise ValueError(f'{label}: prompt did not preserve contract evidence and authority')
            agent_case = case == 'agent_development'
            if ('AGENT-DEVELOPMENT-20261211' in rendering['sourceIds']) != agent_case:
                raise ValueError(f'{label}: agent research provenance mismatch')
            if (agent_notes in prompt) != agent_case:
                raise ValueError(f'{label}: agent references mismatch')
    print(f'PASS profile runtime: {len(models) * len(case_ids)} target/case combinations × 2 actual binary compilations')


def main():
    parser = argparse.ArgumentParser(description='Verify prompt profiles against the schema and an optional compiler binary')
    parser.add_argument('--binary', type=Path)
    args = parser.parse_args()
    cases=load('prompts/cases.json')
    recipes={name:load(f'prompts/{name}.json') for name in ('frontier','default','previous')}
    targets=[{'type':'frontier'},{'type':'default'},{'type':'previous'}]
    expected_models={'frontier':'gpt-6-astra','default':'gpt-5.6-sol','previous':'gpt-4.1'}
    option_schema=load('schemas/prompt-options.schema.json')
    compilation=load('schemas/compilation-input.schema.json')
    source=load('examples/queue-repair.json')
    ids=[item['id'] for item in cases]
    assert len(ids)==len(set(ids)) and "agent_development" in ids
    for name,recipe in recipes.items():
        assert recipe['researchedAsOf']=='2026-09-05'
        assert set(recipe['cases'])==set(ids)
        assert len(recipe['sourceIds'])>=2
        for case in ids:
            if name=='previous':
                assert len(recipe['cases'][case]['steps'])==4
            else:
                assert isinstance(recipe['cases'][case]['focus'],str) and recipe['cases'][case]['focus'].strip()
    assert all(recipes['frontier']['cases'][c]['focus'] != recipes['default']['cases'][c]['focus'] for c in ids)
    for target in targets:
        validate({'target':target,'case':'auto'}, option_schema)
        for case in ids:
            validate({'contract':source,'promptOptions':{'target':target,'case':case}}, compilation)
    invalid=[
      {'target':{'type':'astra'}},
      {'target':{'type':'previous','model':'gpt-4.1'}},
      {'target':{'type':'future'}},
      {'target':{'type':'default'},'extra':True},
    ]
    for value in invalid:
        try: validate(value,option_schema)
        except jsonschema.ValidationError: pass
        else: raise AssertionError(f'invalid profile accepted: {value}')
    catalog_text=(ROOT/'src/prompt_profile.rs').read_text()
    for typ,model in expected_models.items():
        assert f'"{typ}"' in catalog_text and f'"{model}"' in catalog_text
    print(f'PASS profile static: {len(ids)} cases × 3 exact target/model types; no secondary model selector')
    print('PASS profile static: independent frontier/default/previous recipes, strict schema, dated provenance')
    if args.binary is None:
        print('NOT_RUN profile runtime: supply --binary PATH to run the compiler matrix')
    else:
        verify_runtime(args.binary, expected_models, ids, source)


if __name__ == '__main__':
    try:
        main()
    except (ValueError, OSError, subprocess.SubprocessError, AttributeError) as error:
        print(f'FAIL profile runtime: {error}', file=sys.stderr)
        raise SystemExit(1)
