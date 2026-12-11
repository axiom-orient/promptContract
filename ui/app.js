'use strict';

const MAX_MESSAGES = 24;
const MAX_MESSAGE_LENGTH = 2400;

const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];

const elements = {
  promptType: $('#prompt-type'),
  promptCase: $('#prompt-case'),
  rerender: $('#rerender-prompt'),
  renderingInfo: $('#rendering-info'),
  siteHeader: $('#site-header'),
  promptEmpty: $('#prompt-empty'),
  conversation: $('#conversation'),
  composer: $('#composer'),
  input: $('#message-input'),
  send: $('#send-button'),
  questionActions: $('#question-actions'),
  errorPanel: $('#error-panel'),
  errorList: $('#error-list'),
  result: $('#result'),
  resultTitle: $('#result-title'),
  fixtureNotice: $('#fixture-notice'),
  promptOutput: $('#prompt-output'),
  promptSearch: $('#prompt-search'),
  promptSearchCount: $('#prompt-search-count'),
  modeStage: $('#mode-stage'),
  modeGeneral: $('#mode-general'),
  stageNavigator: $('.stage-navigator'),
  stagePickerToggle: $('#stage-picker-toggle'),
  stagePickerClose: $('#stage-picker-close'),
  stageSummary: $('#stage-summary'),
  stageMap: $('#stage-map'),
  stageDetail: $('#stage-detail'),
  stageGuidance: $('#stage-guidance'),
  releasePermission: $('#release-permission'),
  releaseApproval: $('#release-approval'),
  libraryCount: $('#library-count'),
  librarySearch: $('#library-search'),
  libraryEmpty: $('#library-empty'),
  libraryList: $('#library-list'),
  copy: $('#copy-prompt'),
  download: $('#download-prompt'),
  reset: $('#new-conversation'),
  toast: $('#toast'),
};

const initialState = () => ({
  messages: [],
  currentContract: null,
  prompt: '',
  rendering: null,
  workMode: 'general',
  stages: [],
  selectedStageId: null,
  selectedStageContext: null,
  library: [],
  activeLibraryId: null,
  searchActive: false,
  searchComposing: false,
  stagePickerOpen: false,
  busy: false,
});

let state = initialState();
let lastSmallViewport = false;
let librarySearchTimer = null;
let libraryRequestSequence = 0;
let stageRequestSequence = 0;

function isPlainObject(value) {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

function appendMessage(role, content) {
  const message = { role, content: String(content).trim().slice(0, MAX_MESSAGE_LENGTH) };
  if (!message.content) return null;
  if (state.messages.at(-1)?.role === role) {
    throw new Error('대화 역할이 연속되어 provider 계약을 만들 수 없습니다.');
  }
  state.messages.push(message);
  while (state.messages.length > MAX_MESSAGES) state.messages.splice(0, 2);
  renderConversation();
  return message;
}

// Rolls back by object identity: the stored message is trimmed and truncated,
// so comparing text would silently skip the rollback and leave two user turns
// in a row, which the next send cannot recover from.
function rollbackMessage(message) {
  if (!message || state.messages.at(-1) !== message) return;
  state.messages.pop();
  renderConversation();
}

function renderConversation() {
  elements.conversation.replaceChildren();
  elements.conversation.append(welcomeMessage());
  for (const message of state.messages) {
    elements.conversation.append(messageElement(message));
  }
  elements.conversation.scrollTop = elements.conversation.scrollHeight;
}

function welcomeMessage() {
  return messageElement({ role: 'assistant', content: '작업을 한두 문장으로 말해 주세요.' });
}

function messageElement(message, note = '') {
  const article = document.createElement('article');
  article.className = `message ${message.role}-message`;
  const avatar = document.createElement('div');
  avatar.className = 'avatar';
  avatar.setAttribute('aria-hidden', 'true');
  avatar.textContent = message.role === 'assistant' ? 'P' : '나';
  const bubble = document.createElement('div');
  bubble.className = 'bubble';
  const paragraph = document.createElement('p');
  paragraph.textContent = message.content;
  bubble.append(paragraph);
  if (note) {
    const small = document.createElement('p');
    small.className = 'message-note';
    small.textContent = note;
    bubble.append(small);
  }
  article.append(avatar, bubble);
  return article;
}

function promptOptions() {
  return {
    target: { type: elements.promptType.value },
    case: elements.promptCase.value,
  };
}

function renderTargetControls() {
  elements.promptType.disabled = state.busy;
  elements.promptCase.disabled = state.busy;
  elements.rerender.disabled = state.busy || !state.currentContract;
}

function renderingLabel(rendering) {
  if (!rendering) return '대상 모델 미기록 · 기존 결과';
  return `${rendering.model || '대상 미확인'} · ${rendering.target?.type || '타입 미확인'} · ${rendering.resolvedCase} · ${rendering.profileId} · 모델 실측 평가 전`;
}

function updateRenderingInfo() {
  // Label the saved/rendered result, never the current dropdown selection.
  elements.renderingInfo.textContent = renderingLabel(state.rendering);
}

async function loadProfiles() {
  const response = await fetch('/api/profiles');
  const body = await response.json();
  if (!response.ok || !Array.isArray(body?.cases)) throw new Error('프롬프트 프로필을 불러오지 못했습니다.');
  for (const item of body.cases) {
    const option = document.createElement('option');
    option.value = item.id;
    option.textContent = item.name;
    elements.promptCase.append(option);
  }
}

async function rerenderPrompt() {
  if (state.busy || !state.currentContract) return;
  hideErrors();
  setBusy(true);
  try {
    const response = await fetch('/api/compile', {
      method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ contract: state.currentContract, promptOptions: promptOptions() }),
    });
    const body = await response.json();
    if (!response.ok || body?.status !== 'valid' || typeof body.prompt !== 'string' || !body?.metadata?.rendering) {
      throw new Error((body?.diagnostics || []).map((item) => `${item.code}: ${item.message}`).join('; ') || '재출력에 실패했습니다.');
    }
    state.prompt = body.prompt;
    state.rendering = body.metadata.rendering;
    state.activeLibraryId = null;
    elements.resultTitle.textContent = '현재 계약 재출력 · 보관함 미저장';
    renderPrompt();
    updateRenderingInfo();
  } catch (error) {
    showErrors([networkErrorMessage(error)]);
  } finally {
    setBusy(false);
  }
}

function selectedStage() {
  return state.workMode === 'stage'
    ? state.stages.find((stage) => stage.id === state.selectedStageId)
    : undefined;
}

function settings() {
  const stage = selectedStage();
  const value = {
    workspace: '.',
    responseLanguage: 'ko',
    permission: 'auto',
    mentalModels: 'auto',
    promptOptions: promptOptions(),
  };
  if (state.workMode === 'stage' && state.selectedStageContext) {
    value.extraContext = state.selectedStageContext;
  }
  if (stage?.authorityRequirement === 'read_only') {
    value.permission = 'read_only';
  } else if (stage?.authorityRequirement === 'external_side_effect' && elements.releaseApproval.checked) {
    value.permission = 'external_side_effect';
  }
  return value;
}

function providerRequest() {
  return {
    schemaVersion: 1,
    operation: 'draft-development-contract',
    requestId: requestId(),
    conversation: state.messages,
    settings: settings(),
    ...(state.currentContract ? { currentContract: state.currentContract } : {}),
  };
}

function requestId() {
  if (globalThis.crypto?.randomUUID) return `draft-${crypto.randomUUID()}`;
  return `draft-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

async function submitMessage(text) {
  if (state.busy) return;
  if (state.workMode === 'stage' && !state.selectedStageContext) {
    elements.input.value = text;
    showErrors(['개발 작업 유형을 선택한 뒤 생성하세요.']);
    return;
  }
  if (selectedStage()?.authorityRequirement === 'external_side_effect' && !elements.releaseApproval.checked) {
    elements.input.value = text;
    showErrors(['배포 대상과 허용 범위를 적고 승인해 주세요. 출시 준비를 확인하려면 독립 검증을 선택하세요.']);
    return;
  }
  hideErrors();
  hideQuestionActions();
  setBusy(true);
  let pending = null;
  try {
    pending = appendMessage('user', text);
    const response = await fetch('/api/draft', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(providerRequest()),
    });
    const body = await response.json().catch(() => null);
    if (!response.ok) throw providerError(body, response.status);
    if (body?.status === 'question') {
      appendMessage('assistant', body.question);
      showQuestionActions(body.suggestedAnswers || []);
      elements.input.placeholder = '답변을 적으세요';
      elements.input.focus();
      return;
    }
    if (body?.status !== 'compiled' || !isPlainObject(body.contract) || typeof body.prompt !== 'string' || !body.rendering) {
      throw new Error('provider 응답이 예상한 질문 또는 컴파일 결과 형식이 아닙니다.');
    }
    state.currentContract = body.contract;
    state.prompt = body.prompt;
    state.rendering = body.rendering;
    elements.releaseApproval.checked = false;
    updateRenderingInfo();
    appendMessage('assistant', '프롬프트를 만들었습니다.');
    showResult(body);
  } catch (error) {
    rollbackMessage(pending);
    elements.input.value = text;
    showErrors([networkErrorMessage(error)]);
  } finally {
    setBusy(false);
  }
}

function networkErrorMessage(error) {
  if (error instanceof TypeError && error.message === 'Failed to fetch') {
    return '로컬 UI 서버에 연결할 수 없습니다. 서버가 실행 중인지 확인한 뒤 페이지를 새로고침하세요.';
  }
  return error instanceof Error ? error.message : String(error);
}

function providerError(body, status) {
  const error = body?.error;
  if (error && typeof error.message === 'string') {
    const retry = error.retryable ? ' 다시 시도할 수 있습니다.' : '';
    const guidance = providerGuidance(error.code);
    return new Error(`${error.code || `HTTP_${status}`}: ${error.message}${retry}${guidance}`);
  }
  return new Error(`provider 요청이 HTTP ${status}로 실패했습니다.`);
}

function providerGuidance(code) {
  const guidance = {
    PROVIDER_CONFIGURATION_INVALID: ' 터미널에서 scripts/run-local.sh login을 실행한 뒤 scripts/run-local.sh ui로 다시 시작하세요.',
    PROVIDER_RUNTIME_UNAVAILABLE: ' 터미널에서 scripts/run-local.sh login을 실행해 검증된 runtime을 준비하세요.',
    AUTHENTICATION_REQUIRED: ' 터미널에서 scripts/run-local.sh login을 실행하세요.',
  };
  return guidance[code] || '';
}

function setBusy(value) {
  state.busy = value;
  renderTargetControls();
  elements.send.disabled = value;
  elements.reset.disabled = value;
  elements.input.disabled = value;
  elements.releaseApproval.disabled = value;
  elements.send.textContent = value ? '생성 중…' : state.currentContract ? '수정 반영' : '생성';
}

function renderStageMap() {
  elements.stageMap.replaceChildren();
  const selected = selectedStage();
  elements.stageSummary.textContent = selected?.name || '선택';
  elements.stageGuidance.textContent = selected ? selected.useWhen + '. ' + selected.evidence : '';
  elements.stageGuidance.hidden = !selected;
  elements.releasePermission.hidden = selected?.authorityRequirement !== 'external_side_effect';
  for (const stage of state.stages) {
    const item = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'stage-card';
    button.setAttribute('aria-pressed', String(stage.id === state.selectedStageId));
    button.dataset.stageId = stage.id;
    button.textContent = stage.name;
    button.title = stage.useWhen;
    button.addEventListener('click', () => selectStage(stage.id));
    item.append(button);
    elements.stageMap.append(item);
  }
}

function renderWorkMode() {
  const stageMode = state.workMode === 'stage';
  elements.modeStage.setAttribute('aria-pressed', String(stageMode));
  elements.modeGeneral.setAttribute('aria-pressed', String(!stageMode));
  elements.stagePickerToggle.hidden = !stageMode;
  elements.stageNavigator.hidden = !stageMode;
  elements.stageMap.hidden = !stageMode;
  if (!stageMode) {
    closeStagePicker();
  } else if (!isSmallViewport() && !state.searchActive) {
    setStagePickerOpen(true);
  } else {
    setStagePickerOpen(state.stagePickerOpen);
  }
  elements.stageDetail.hidden = true;
}

function isSmallViewport() {
  return globalThis.matchMedia?.('(max-width: 860px)').matches ?? false;
}

function setSearchActive(active) {
  state.searchActive = Boolean(active);
  elements.siteHeader.classList.toggle('search-active', state.searchActive);
  if (state.searchActive) {
    closeStagePicker();
  } else if (state.workMode === 'stage' && !isSmallViewport()) {
    setStagePickerOpen(true);
  }
}

function setStagePickerOpen(open) {
  const next = Boolean(open) && state.workMode === 'stage';
  state.stagePickerOpen = next;
  elements.stageNavigator.classList.toggle('is-open', next);
  elements.stagePickerToggle.setAttribute('aria-expanded', String(next));
}

function closeStagePicker() {
  setStagePickerOpen(false);
}

function toggleStagePicker() {
  if (state.workMode !== 'stage') return;
  if (state.searchActive) setSearchActive(false);
  const open = !state.stagePickerOpen;
  setStagePickerOpen(open);
  if (open) {
    const selected = elements.stageMap.querySelector('[aria-pressed="true"]');
    (selected || elements.stageMap.querySelector('.stage-card'))?.focus();
  } else {
    elements.stagePickerToggle.focus();
  }
}

function startDraft() {
  state.messages = [];
  state.currentContract = null;
  state.activeLibraryId = null;
  elements.releaseApproval.checked = false;
  elements.input.placeholder = '무엇을 만들까요?';
  hideErrors();
  hideQuestionActions();
  renderConversation();
  setBusy(false);
}

function setWorkMode(mode) {
  if (state.busy || state.workMode === mode) return;
  stageRequestSequence += 1;
  state.workMode = mode === 'general' ? 'general' : 'stage';
  state.selectedStageId = null;
  state.selectedStageContext = null;
  startDraft();
  renderWorkMode();
  renderStageMap();
  loadLibrary().catch((error) => showErrors([networkErrorMessage(error)]));
}

async function selectStage(stageId) {
  if (state.busy) return;
  const stage = state.stages.find((item) => item.id === stageId);
  if (!stage) return;
  if (selectedStage()?.id !== stageId) startDraft();
  state.workMode = 'stage';
  state.selectedStageId = stage.id;
  state.selectedStageContext = null;
  const requestSequence = ++stageRequestSequence;
  renderWorkMode();
  renderStageMap();
  elements.stageDetail.hidden = true;
  try {
    const response = await fetch('/api/stages/' + encodeURIComponent(stage.id) + '/context');
    const body = await response.json().catch(() => null);
    if (!response.ok || typeof body?.context !== 'string') {
      throw new Error('선택한 작업 유형을 불러오지 못했습니다.');
    }
    if (requestSequence !== stageRequestSequence || state.workMode !== 'stage' || state.selectedStageId !== stage.id) return;
    state.selectedStageContext = body.context;
    if (isSmallViewport()) closeStagePicker();
    await loadLibrary();
  } catch (error) {
    if (requestSequence !== stageRequestSequence) return;
    state.selectedStageContext = null;
    elements.stageDetail.hidden = false;
    elements.stageDetail.textContent = networkErrorMessage(error);
  }
}

async function loadStages() {
  const response = await fetch('/api/stages');
  const body = await response.json().catch(() => null);
  if (!response.ok || !Array.isArray(body?.stages)) {
    throw new Error('개발 작업 유형을 불러오지 못했습니다.');
  }
  state.stages = body.stages;
  renderWorkMode();
  renderStageMap();
}

async function loadLibrary() {
  const requestSequence = ++libraryRequestSequence;
  const params = new URLSearchParams();
  const query = elements.librarySearch.value.trim();
  if (query) params.set('query', query);
  if (state.workMode === 'stage' && state.selectedStageId) {
    params.set('stage', state.selectedStageId);
  }
  const suffix = params.toString() ? '?' + params.toString() : '';
  const response = await fetch('/api/prompts' + suffix);
  const body = await response.json().catch(() => null);
  if (!response.ok || !Array.isArray(body?.prompts)) {
    throw new Error('저장된 프롬프트를 불러오지 못했습니다.');
  }
  if (requestSequence !== libraryRequestSequence) return;
  state.library = body.prompts;
  renderLibrary();
}

function scheduleLibraryLoad() {
  clearTimeout(librarySearchTimer);
  librarySearchTimer = setTimeout(() => {
    loadLibrary().catch((error) => showErrors([networkErrorMessage(error)]));
  }, 120);
}

function renderLibrary() {
  elements.libraryList.replaceChildren();
  elements.libraryCount.textContent = state.library.length + '개';
  elements.libraryEmpty.hidden = state.library.length !== 0;
  for (const item of state.library) {
    const entry = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'library-card';
    button.setAttribute('aria-pressed', String(item.id === state.activeLibraryId));
    const stage = document.createElement('span');
    stage.className = 'library-card-stage';
    stage.textContent = item.stageId || '일반';
    const title = document.createElement('strong');
    title.textContent = item.title || '제목 없는 프롬프트';
    const excerpt = document.createElement('span');
    excerpt.className = 'library-card-excerpt';
    excerpt.textContent = promptExcerpt(item.prompt);
    const meta = document.createElement('small');
    meta.textContent = '사용 ' + item.useCount + '회 · ' + renderingLabel(item.rendering);
    const arrow = document.createElement('span');
    arrow.className = 'library-card-arrow';
    arrow.setAttribute('aria-hidden', 'true');
    arrow.textContent = '↗';
    button.append(stage, title, excerpt, meta, arrow);
    button.addEventListener('click', () => selectLibrary(item));
    entry.append(button);
    elements.libraryList.append(entry);
  }
}

function promptExcerpt(prompt) {
  const excerpt = String(prompt || '')
    .replace(/^#+\s.*$/gm, '')
    .replace(/\s+/g, ' ')
    .trim();
  return excerpt ? excerpt.slice(0, 120) : '실행 가능한 작업 프롬프트';
}

function selectLibrary(item) {
  if (state.busy) return;
  stageRequestSequence += 1;
  state.prompt = item.prompt;
  state.rendering = item.rendering || null;
  if (state.rendering) {
    elements.promptType.value = state.rendering.target.type;
    elements.promptCase.value = state.rendering.resolvedCase;
  }
  updateRenderingInfo();
  state.currentContract = item.contract;
  state.messages = [];
  state.selectedStageContext = null;
  elements.releaseApproval.checked = false;
  renderConversation();
  state.activeLibraryId = item.id;
  const knownStage = state.stages.find((stage) => stage.id === item.stageId);
  state.workMode = knownStage ? 'stage' : 'general';
  state.selectedStageId = knownStage?.id || null;
  renderWorkMode();
  if (isSmallViewport()) closeStagePicker();
  elements.promptSearch.value = '';
  elements.result.hidden = false;
  elements.promptEmpty.hidden = true;
  elements.fixtureNotice.hidden = !(item.provider?.adapter === 'test-fixture' || item.provider?.model === 'deterministic-fixture');
  elements.resultTitle.textContent = item.stageName || '저장된 프롬프트';
  elements.input.placeholder = '수정할 내용을 적으세요';
  setBusy(false);
  renderStageMap();
  if (knownStage) selectStage(knownStage.id);
  renderPrompt();
  elements.promptOutput.focus();
}

function renderPrompt() {
  const source = state.prompt;
  const query = elements.promptSearch.value.trim();
  elements.promptOutput.replaceChildren();
  if (!source || !query) {
    elements.promptOutput.textContent = source;
    elements.promptSearchCount.textContent = '검색어를 입력하세요';
    return;
  }

  const normalized = source.toLocaleLowerCase();
  const needle = query.toLocaleLowerCase();
  let cursor = 0;
  let matches = 0;
  while (cursor < source.length) {
    const index = normalized.indexOf(needle, cursor);
    if (index < 0) {
      elements.promptOutput.append(document.createTextNode(source.slice(cursor)));
      break;
    }
    if (index > cursor) {
      elements.promptOutput.append(document.createTextNode(source.slice(cursor, index)));
    }
    const mark = document.createElement('mark');
    mark.textContent = source.slice(index, index + query.length);
    elements.promptOutput.append(mark);
    cursor = index + query.length;
    matches += 1;
  }
  elements.promptSearchCount.textContent = matches ? `${matches}개 일치` : '일치 없음';
}

function showQuestionActions(answers) {
  elements.questionActions.replaceChildren();
  for (const answer of answers.slice(0, 4)) {
    if (typeof answer !== 'string' || !answer.trim()) continue;
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = answer;
    button.addEventListener('click', () => submitMessage(answer));
    elements.questionActions.append(button);
  }
  elements.questionActions.hidden = elements.questionActions.childElementCount === 0;
}

function hideQuestionActions() {
  elements.questionActions.hidden = true;
  elements.questionActions.replaceChildren();
}

function showResult(body) {
  const fixture = body?.provider?.adapter === 'test-fixture'
    || body?.provider?.model === 'deterministic-fixture';
  state.activeLibraryId = body?.library?.id || null;
  elements.input.placeholder = '수정할 내용을 적으세요';
  renderPrompt();
  loadLibrary().catch((error) => showErrors([networkErrorMessage(error)]));
  elements.result.hidden = false;
  elements.promptEmpty.hidden = true;
  elements.fixtureNotice.hidden = !fixture;
  elements.resultTitle.textContent = body?.library?.stageName
    ? body.library.stageName
    : fixture ? '테스트 예시' : '생성 결과';
  elements.resultTitle.focus();
}

function hideErrors() {
  elements.errorPanel.hidden = true;
  elements.errorList.replaceChildren();
}

function showErrors(messages) {
  elements.errorList.replaceChildren();
  for (const message of messages) {
    const item = document.createElement('li');
    item.textContent = message;
    elements.errorList.append(item);
  }
  elements.errorPanel.hidden = false;
  elements.errorPanel.focus();
}

function showToast(message) {
  elements.toast.textContent = message;
  elements.toast.hidden = false;
  clearTimeout(showToast.timer);
  showToast.timer = setTimeout(() => { elements.toast.hidden = true; }, 2600);
}

function resetConversation() {
  if (state.busy) return;
  stageRequestSequence += 1;
  const stages = state.stages;
  const workMode = state.workMode;
  const selectedStageId = state.selectedStageId;
  const selectedStageContext = state.selectedStageContext;
  state = initialState();
  updateRenderingInfo();
  renderTargetControls();
  state.stages = stages;
  state.workMode = workMode;
  state.selectedStageId = selectedStageId;
  state.selectedStageContext = selectedStageContext;
  elements.releaseApproval.checked = false;
  setSearchActive(false);
  elements.result.hidden = true;
  elements.promptEmpty.hidden = false;
  elements.fixtureNotice.hidden = true;
  elements.resultTitle.textContent = '생성 결과';
  elements.send.textContent = '생성';
  elements.promptOutput.textContent = '';
  elements.promptSearch.value = '';
  elements.promptSearchCount.textContent = '검색어를 입력하세요';
  state.activeLibraryId = null;
  closeStagePicker();
  renderWorkMode();
  renderStageMap();
  loadLibrary().catch((error) => showErrors([networkErrorMessage(error)]));
  elements.input.value = '';
  elements.input.placeholder = '무엇을 만들까요?';
  hideErrors();
  hideQuestionActions();
  renderConversation();
  elements.input.focus();
}

async function copyPrompt() {
  try {
    await navigator.clipboard.writeText(state.prompt);
    showToast('프롬프트를 복사했습니다.');
  } catch {
    showErrors(['브라우저가 클립보드 쓰기를 허용하지 않았습니다.']);
  }
}

function downloadPrompt() {
  if (!state.prompt) return;
  const blob = new Blob([state.prompt], { type: 'text/markdown;charset=utf-8' });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = 'development-contract.md';
  anchor.rel = 'noopener';
  // The anchor must be in the document and the URL must outlive the click:
  // revoking on the same tick cancels the download in some browsers.
  document.body.append(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

elements.composer.addEventListener('submit', (event) => {
  event.preventDefault();
  const text = elements.input.value.trim();
  if (!text) return;
  elements.input.value = '';
  submitMessage(text);
});

elements.input.addEventListener('keydown', (event) => {
  if (event.key === 'Enter' && !event.shiftKey) {
    event.preventDefault();
    elements.composer.requestSubmit();
  }
});

elements.copy.addEventListener('click', copyPrompt);
elements.download.addEventListener('click', downloadPrompt);
elements.reset.addEventListener('click', resetConversation);
elements.modeStage.addEventListener('click', () => setWorkMode('stage'));
elements.modeGeneral.addEventListener('click', () => setWorkMode('general'));
elements.stagePickerToggle.addEventListener('click', toggleStagePicker);
elements.stagePickerClose.addEventListener('click', closeStagePicker);
elements.promptSearch.addEventListener('input', renderPrompt);
elements.librarySearch.addEventListener('focus', () => setSearchActive(true));
elements.librarySearch.addEventListener('compositionstart', () => {
  state.searchComposing = true;
  setSearchActive(true);
});
elements.librarySearch.addEventListener('compositionend', () => {
  state.searchComposing = false;
  setSearchActive(true);
  scheduleLibraryLoad();
});
elements.librarySearch.addEventListener('focusout', () => {
  requestAnimationFrame(() => {
    if (document.activeElement !== elements.librarySearch && !state.searchComposing) {
      setSearchActive(false);
    }
  });
});
elements.librarySearch.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') {
    elements.librarySearch.blur();
  }
});
elements.librarySearch.addEventListener('input', () => {
  setSearchActive(true);
  if (!state.searchComposing) scheduleLibraryLoad();
});
window.addEventListener('resize', () => {
  const small = isSmallViewport();
  if (small === lastSmallViewport) return;
  lastSmallViewport = small;
  if (state.workMode === 'stage' && !state.searchActive) {
    setStagePickerOpen(!small);
  }
});

elements.promptType.addEventListener('change', renderTargetControls);
elements.rerender.addEventListener('click', rerenderPrompt);
renderTargetControls();
renderConversation();
loadProfiles()
  .then(() => loadStages())
  .then(() => loadLibrary())
  .catch((error) => showErrors([networkErrorMessage(error)]));
