'use strict';
// Unit tests of the actual UI functions in a minimal DOM. Not browser/provider proof.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const test = require('node:test');

class Element {
  constructor() {
    this.value = ''; this.textContent = ''; this.hidden = false;
    this.disabled = false; this.children = []; this.dataset = {};
    this.classList = { toggle() {}, add() {}, remove() {} };
  }
  setAttribute() {}
  append(...children) { this.children.push(...children); }
  replaceChildren(...children) { this.children = children; this.textContent = ''; }
  addEventListener() {}
  focus() {}
  blur() {}
  querySelectorAll() { return []; }
  get childElementCount() { return this.children.length; }
}
function harness(fetch) {
  const elements = new Map();
  const document = {
    querySelector(selector) { if (!elements.has(selector)) elements.set(selector, new Element()); return elements.get(selector); },
    querySelectorAll() { return []; }, createElement() { return new Element(); },
    createTextNode(text) { return {textContent: text}; }, body: new Element(), documentElement: new Element(),
  };
  const context = vm.createContext({document, fetch, console, URLSearchParams, setTimeout, clearTimeout,
    window: { innerWidth: 1280, matchMedia: () => ({matches:false}) },
    requestAnimationFrame: (fn) => fn(), crypto: {randomUUID: () => 'unit-test'},
  });
  const source = fs.readFileSync(path.join(__dirname, '../ui/app.js'), 'utf8');
  const cut = source.indexOf("elements.composer.addEventListener('submit'");
  assert.ok(cut > 0);
  vm.runInContext(source.slice(0, cut), context);
  vm.runInContext("elements.promptType.value='default'; elements.promptCase.value='auto';", context);
  return {run: (code) => vm.runInContext(code, context), elements};
}
const metadata = {target:{type:'frontier'}, model:'gpt-6-astra', resolvedCase:'implementation', profileId:'frontier-20260905.1', strategy:'frontier_autonomy', researchedAsOf:'2026-09-05', sourceIds:['OA-ASTRA-GUIDE'], qualification:'NOT_LIVE_EVALUATED'};
const plain = (value) => JSON.parse(JSON.stringify(value));
const response = (body, ok=true) => ({ok, status: ok?200:422, json: async() => body});

test('target selection serializes without changing authority or generator', () => {
  const h = harness(() => {throw new Error('unexpected fetch');});
  h.run("elements.promptType.value='previous'; elements.promptCase.value='debugging';");
  const settings = plain(h.run('settings()'));
  assert.deepEqual(settings.promptOptions, {target:{type:'previous'},case:'debugging'});
  assert.equal(settings.permission, 'auto');
  assert.equal(settings.model, undefined);
});
test('result provenance is not relabeled when selection changes', () => {
  const h = harness();
  h.run(`state.rendering=${JSON.stringify(metadata)}; elements.promptType.value='previous'; updateRenderingInfo();`);
  assert.match(h.elements.get('#rendering-info').textContent, /gpt-6-astra/);
});
test('rerender invokes only deterministic compile with the existing contract', async () => {
  const calls=[];
  const h=harness(async (...args)=>{calls.push(args);return response({status:'valid',prompt:'new',metadata:{rendering:metadata}});});
  h.run("state.currentContract={task:'same'}; state.prompt='old'; state.activeLibraryId='old-id'; elements.fixtureNotice.hidden=false;");
  await h.run('rerenderPrompt()');
  assert.equal(calls.length,1); assert.equal(calls[0][0],'/api/compile');
  assert.deepEqual(JSON.parse(calls[0][1].body).contract,{task:'same'});
  assert.equal(h.run('state.prompt'),'new'); assert.equal(h.run('state.activeLibraryId'),null);
  assert.equal(h.elements.get('#fixture-notice').hidden,false);
  assert.match(h.elements.get('#result-title').textContent,/미저장/);
  assert.equal(h.run('state.busy'),false);
});
test('failed rerender preserves the old result and provenance', async () => {
  const h=harness(async()=>response({status:'invalid',diagnostics:[{code:'INVALID',message:'bad'}]},false));
  h.run(`state.currentContract={task:'same'};state.prompt='old';state.rendering=${JSON.stringify(metadata)};`);
  await h.run('rerenderPrompt()');
  assert.equal(h.run('state.prompt'),'old');assert.deepEqual(plain(h.run('state.rendering')),metadata);
  assert.equal(h.elements.get('#error-panel').hidden,false);
});
test('historical stage records can be read without selecting a retired stage', () => {
  const h=harness();
  h.run("state.messages=[{role:'user',content:'other project'}];state.selectedStageContext='old';selectLibrary({id:'old',stageId:'G5',prompt:'saved',contract:{task:'saved'},provider:{}});");
  assert.equal(h.run('state.messages.length'),0);assert.equal(h.run('state.selectedStageContext'),null);
  assert.equal(h.run('state.workMode'),'general');assert.equal(h.run('state.selectedStageId'),null);
  assert.equal(h.run('state.prompt'),'saved');
  assert.equal(h.run('state.rendering'),null);assert.match(h.elements.get('#rendering-info').textContent,/미기록/);
});
test('busy state blocks reset and profile changes', () => {
  const h=harness(); h.run("state.prompt='keep';state.currentContract={};setBusy(true);resetConversation();");
  assert.equal(h.run('state.prompt'),'keep');assert.equal(h.elements.get('#prompt-type').disabled,true);
  assert.equal(h.elements.get('#new-conversation').disabled,true);
});
test('missing stage context blocks provider call instead of falling back', async () => {
  let calls=0;const h=harness(async()=>{calls++;throw new Error('unexpected provider');});
  h.run("state.workMode='stage';state.selectedStageId='build';state.selectedStageContext=null;");await h.run("submitMessage('work')");
  assert.equal(calls,0);assert.equal(h.run('state.messages.length'),0);
  assert.equal(h.elements.get('#message-input').value,'work');
  assert.equal(h.elements.get('#error-panel').hidden,false);
});
test('late stage context cannot overwrite a newer stage', async () => {
  const deferred = new Map();
  const h=harness((url)=>url.includes('/context')?new Promise(resolve=>deferred.set(url,resolve)):Promise.resolve(response({prompts:[]})));
  h.run("state.stages=[{id:'diagnose',name:'one'},{id:'build',name:'two'}];");
  const first=h.run("selectStage('diagnose')");const second=h.run("selectStage('build')");
  deferred.get('/api/stages/build/context')(response({context:'second'}));await second;
  deferred.get('/api/stages/diagnose/context')(response({context:'first'}));await first;
  assert.equal(h.run('state.selectedStageContext'),'second');assert.equal(h.run('state.selectedStageId'),'build');
});
test('release permission requires a checked approval and clears when changing work', async () => {
  const requests = [];
  const h = harness(async (url, options) => {
    if (url === '/api/draft') {
      requests.push(JSON.parse(options.body));
      return response({status:'compiled',contract:{task:'release'},prompt:'preview',rendering:metadata});
    }
    return response(url.endsWith('/context') ? {context:'stage-context'} : {prompts:[]});
  });
  h.run("state.stages=[{id:'release',authorityRequirement:'external_side_effect'},{id:'verify',authorityRequirement:'read_only'}];");
  await h.run("selectStage('release')");
  await h.run("submitMessage('Approved candidate and target')");
  assert.equal(requests.length, 0);
  assert.equal(h.elements.get('#message-input').value, 'Approved candidate and target');
  h.run("elements.releaseApproval.checked=true");
  await h.run("submitMessage('Approved candidate and target')");
  assert.equal(requests[0].settings.permission, 'external_side_effect');
  assert.equal(h.elements.get('#release-approval').checked, false);
  await h.run("selectStage('verify')");
  assert.equal(h.run('state.currentContract'), null);
  assert.equal(h.run('settings().permission'), 'read_only');
});
