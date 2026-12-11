# 개발 작업 흐름 연구와 평가

## Sumday·DayPage 실패 사례 보정

GPT-6 Luna max 비교에서 Sumday 진단 네 건은 사전 재현 근거를 받아 정상 종료했다. 8개 유형의 Sumday 구현 두 건은 계약 생성의 형식 오류나 시간 제한에서 중단됐다. DayPage 한 초안은 필수 `response_requirements`를 누락했다. 양쪽의 정상 종료와 인수 통과는 각각 1/4였고 두 흐름이 함께 인수된 쌍은 없었다.

기본 provider는 고정 App Server의 구조화 출력으로 JSON 형태와 필수 필드를 요청한다. 로컬 검증은 같은 권한·단계·멘탈모델 조건을 판정한다. 진단은 같은 후보의 재현 근거를 사용해 원인이 좁혀지면 인계한다. 구현은 합의한 검사가 끝나면 증거와 미확인 항목을 반환한다. 산출물이 준비돼 독립 인수만 남으면 기존 verify 단계로 이어진다. 시간 개선과 최적성은 표본을 맞춰 추가로 판단한다.

이전 Sumday와 DayPage의 구현 요청을 격리 작업 사본에서 다시 실행했다. 승인된 계정의 기본 generator `gpt-5.6-luna`가 두 계약을 첫 시도에 생성했다. 생성한 프롬프트 원문을 각각 GPT-6 Luna max 작업 세션에 전달했다. 두 세션이 정상 종료했고 해당 격리 사본에서 독립 Swift 인수 검사도 통과했다. 생성 모델과 계약 형식이 앞선 쌍별 비교에서 바뀌었으므로 이 결과는 재검증 근거로 기록한다.

## 2026-12-10 GPT-6 Luna max 반복 비교

새로운 로컬 과제 세 개를 각각 두 번씩 실행했다. ctx는 검색 종류 필터, AxiomCollect는 HTTP 날짜 기반 재시도, Heading은 에이전트 평가 사용량 기록을 구현 대상으로 삼았다. G0·G5의 단계 의미를 복원하고 현재 공통 컴파일러와 렌더러를 양쪽에 적용했다. 새 작업 사본과 세션에서 계약 생성과 실행에 GPT-6 Luna의 max를 지정했다. 33개 세션의 모델·추론 노력과 전달한 프롬프트를 실행 기록으로 확인했다.

| 흐름 | 최초 산출물 인수 | 최종 산출물 인수 | 계약 재생성 | 코드 재작업 | 시간 중앙값 | 관측 비용 하한 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| G0~G9 | 3/6 | 3/6 | 4 | 0 | 328.0초 | $0.0966 |
| 8개 유형 | 2/6 | 2/6 | 5 | 1 | 338.9초 | $0.1097 |

버그 네 건은 읽기 전용 진단에서 중단됐다. 인수된 산출물 다섯 건은 모두 에이전트가 시간 제한에 도달한 뒤 디스크에서 독립 검사로 확인했다. 양쪽이 함께 인수된 쌍은 한 개였고 두 실행의 최종 사용량은 부분 관측이었다. 비용과 전체 흐름의 우위는 `[UNVERIFIED]`다. ctx 후보에는 기존 경고와 구별되는 새 린트 경고 세 건도 관측됐다. 별도 린트 검사는 사전에 고정한 인수율에서 분리했다.

CLI를 명령 실행 중에 중단하자 사용량이 없었다. 같은 프롬프트를 App Server에서 실행하면 중단 전에 입력 19,993토큰과 출력 242토큰이 관측됐다. 첫 사용량 이벤트보다 빠르게 중단하면 수치가 없었다. 본 비교의 타임아웃 13건 중 11건에서 중단 전 사용량을 수집했고, 두 건은 미관측으로 남겼다. 비용은 GPT-6 Luna Standard API 단가로 환산했다. [GPT-6 Luna 단가](https://developers.openai.com/api/docs/models/gpt-6-luna) · [Codex App Server](https://learn.chatgpt.com/docs/app-server)

두 흐름에서 관측한 빈 후보 식별 목록은 스키마와 Rust 검증 결과가 달랐다. 실행자·판정자에게 `candidate_identity`가 필요하다는 규칙을 스키마와 생성 지침에 맞췄다. Heading에서 실제로 거부된 `Execution times out` 초안은 같은 내용으로 다시 컴파일해 정상 렌더링을 확인했다. 추가 실행에서 증거의 절대 경로에 들어 있는 `recovery`가 요구로 오인됐다. 요청 적합성 검사는 경로 토큰을 빼고 실패·시간 제한·재시작·복구 요구를 읽는다.

보정한 스키마와 생성 지침으로 ctx와 Heading 계약을 GPT-6 Luna max에서 다시 생성했다. 두 계약은 첫 시도에 컴파일됐다. 이 재검증은 표의 분모에서 분리했다.

## 2026-12-10 실사용 비교

기존 단계의 소스 일부를 복원한 실행 파일과 현재 8개 작업 유형을 같은 과제에서 실행했다. 로그인된 Codex CLI에 GPT-5.6 Luna와 medium을 지정했다. 같은 모델로 계약을 생성했고 검증된 프롬프트의 바이트 그대로 작업 에이전트에 전달했다. 실험용 구독 어댑터를 Rust provider 인터페이스에 명시했고, 각 과제의 초기 모델 생성은 단계당 최대 두 번 시도했다.

| 과제 | G0~G9 최초 → 최종 인수 | 8개 유형 초기 | 생성·검증 보정 후 실제 인수 |
| --- | --- | --- | --- |
| VisualPrototypeWorkflow 스토리보드 | 7/9 → 9/9 | 구현 프롬프트 거부 | 9/9 |
| promptContract 컴파일러 매트릭스 검증 | 6/6 → 6/6 | 진단 완료, 구현 프롬프트 거부 | 6/6 |
| AgentHarness 로컬 검증 실행기 | 4/5 → 4/5 | 구현 프롬프트 거부 | 5/5 |

생성 실패에서 목록 상한 초과, 단계 요구 누락, 실패 대응 표현의 판정 불일치를 관찰했다. 스토리보드의 실제 후보가 잘못된 입력을 쓰기 전에 거부하도록 명시했는데도 실패 어휘 검사에 걸렸다. 같은 후보를 수정 없이 다시 검사해 보정 전 거부와 보정 후 통과를 확인했다. 그 프롬프트로 실제 구현을 실행했다. 이후 새 모델 생성에서도 스토리보드·버그·검증 실행기 계약이 각각 한 번에 통과했다. 버그와 검증 실행기에는 관측된 오류에 대한 보정 지침을 입력으로 제공했다.

계약 생성 지침에 스키마 목록 상한과 단계 요구가 차지하는 한 칸을 명시했다. 실패 조건을 대응과 함께 작성하도록 했다. 계약 검증은 구체적인 거부 대응도 실패 동작으로 인정한다. `verify_prompt_profiles.py --binary PATH`는 실제 컴파일러로 48가지의 결과를 각각 두 번 실행해 확인한다.

소요 시간과 모델이 보고한 토큰으로 비용 환산액을 기록했다. 시간 제한에 도달한 세션은 완료 사용량이 없어 그 과제의 환산액이 하한이다. 스토리보드 검사에서 처음 가정한 출력 경로를 CLI가 보고한 실제 경로로 바로잡아 동일 패치를 다시 검사했다. 과제별 한 쌍이고 보정 후에 추가 실행을 수행했으므로, 어떤 단계 구조가 일반적으로 가장 빠르거나 저렴한지는 `[UNVERIFIED]`다.

## 2026-12-10 결정

순서가 있는 수명주기는 출시 준비 목록과 신규 프로젝트 설명에 도움이 된다. 이번 구현의 기준은 **현재 정보로 끝낼 수 있는 하나의 작업과 그 결과를 판정할 증거**다. 조사한 자료에서 모든 개발 업무에 최적인 고정 단계를 입증한 비교는 확인하지 못했다.

기존 구현은 10개 노드에 증거, 멘탈모델과 승인 조건을 제공했다. CLI는 개별 단계로 직접 진입할 수 있었다. 자동 선택은 요청과 관계없이 늘 G0였고, next와 rollback은 순서상 이웃으로 고정됐다. 사용자가 가치 가정을 싸게 검증할 단계가 따로 없었다. G9에는 다음 작업이 없고 돌아갈 곳은 G8이었다. 이 관계는 프롬프트에 적히는 인계 조건에 해당한다.

## 조사 근거

문제를 확인하는 방법, 설계와 작업 크기, 에이전트 실행 및 평가, 승인과 운영을 나누어 확인했다. 이론과 실무 원칙은 설계 이유로 사용했다. 실험 결과는 조사 대상과 측정 단위를 확인한 범위에서만 인용했다. 변동하는 플랫폼 자료는 2026년 12월 10일 기준으로 확인했다.

### 문제 발견과 작은 변경

| 1차 자료 | 확인한 내용과 적용 |
| --- | --- |
| [GOV.UK Discovery](https://www.gov.uk/service-manual/agile-delivery/how-the-discovery-phase-works) | 실제 사용자와 제약을 확인하고 투자할 가치가 없으면 멈춘다. discover에 명시적 종료 조건을 둔다. |
| [GOV.UK Alpha](https://www.gov.uk/service-manual/agile-delivery/how-the-alpha-phase-works) | 어렵고 위험한 가정에 집중한 최소 시제품에서 선택을 검증한다. probe 결과는 설계 진입, 문제 재검토, 실험 종료로 이어진다. |
| [Royce, Managing the Development of Large Software Systems](https://www.praxisframework.org/files/royce1970.pdf) | 단계 이름은 활용할 수 있지만 한 번씩 통과하는 구조에는 위험이 있다. 초기 검토와 반복으로 비싼 후반 재작업을 줄이는 근거로 읽었다. |
| [Deming Institute, PDSA](https://deming.org/explore/pdsa/) | 변화 전에 예측을 정하고 실제 관찰과 비교한다. probe, diagnose, operate가 같은 관찰에서 다른 결정을 내릴 수 있다. |
| [Parnas, On the Criteria To Be Used in Decomposing Systems into Modules](https://cse.hkust.edu.hk/~charlesz/comp610/paper/p1053-parnas.pdf) | 함께 바뀌는 결정에 맞춰 모듈 경계를 잡는다. 계약, 도구 사용, 상태와 I/O의 책임을 구체화한다. |
| [DORA, Working in Small Batches](https://dora.dev/capabilities/working-in-small-batches/) | 작고 독립적으로 확인할 수 있는 작업은 피드백을 앞당긴다. 계획은 첫 완결 단위를 정하는 데 사용하고 구현에서는 사용자 결과까지 연결한다. |
| [Martin Fowler, Test Driven Development](https://martinfowler.com/bliki/TestDrivenDevelopment.html) | 읽을 수 있는 짧은 테스트와 구현을 함께 반복한다. build가 초기 검증을 수행하고 verify는 별도의 인수 판단을 맡는다. |
| [DORA, AI-assisted Software Development](https://dora.dev/research/2025/dora-report/) | 2025년 조사에 따르면 기존 팀·제품·개발 관행이 AI 효과에 영향을 준다. 모델 교체보다 작업 단위와 피드백 품질을 먼저 본다. 조사 결과를 이번 저장소의 인과 효과로 해석하지 않는다. |

### 코딩 에이전트의 성과가 달라지는 이유

| 1차 자료 | 측정 범위와 설계 결정 |
| --- | --- |
| [Peng 등, GitHub Copilot 통제 실험](https://arxiv.org/abs/2302.06590) | 명세와 테스트가 명확한 JavaScript 서버 과제에서 처리 시간이 짧아졌다. 과제 범위가 좁으므로 전체 제품 전달 속도로 환산할 수 없다. |
| [METR, 숙련 오픈소스 개발자 무작위 실험](https://metr.org/blog/2025-07-10-early-2025-ai-experienced-os-dev-study/) | 2025년 초기 도구를 사용한 기존 코드베이스 과제에서는 완료 시간이 평균 19% 늘었다. 익숙한 저장소와 도구 적응 비용도 비교해야 한다. |
| [METR, 2026년 실험 설계 갱신](https://metr.org/blog/2026-02-24-uplift-update/) | 후속 원자료는 일부 속도 개선을 시사하지만 참여와 작업 선택 편향이 효과 크기를 흐린다. 새 방식은 실제 저장소와 과제 유형별로 비교한다. |
| [Anthropic, Agentic Coding and Persistent Returns to Expertise](https://www.anthropic.com/research/claude-code-expertise) | 2025년 10월~2026년 4월의 대화 관찰에서 사용자는 계획 결정을, 에이전트는 실행 결정을 주로 담당했다. 관측 연구이므로 사람이나 에이전트의 선택을 고정할 근거로 사용하지 않았다. |
| [Lyttelton·Massenkoff·Wilmers, Coding Agents in the Social Sciences, 2026-12-07](https://www.anthropic.com/research/working-papers/2026-03) | 400명에게 무작위로 도구 접근을 배정했다. 처리군은 더 많은 실증 프로젝트를 시작했다. 관측 기간 내 완성 논문 증가는 확인되지 않았다. 부분 과제의 속도와 사용자 결과를 각각 기록할 이유다. |
| [METR, Task-Completion Time Horizons](https://metr.org/time-horizons/) | 시간 지평은 주어진 과제 모음과 에이전트 실행 구성에서 추정한다. 다른 환경의 장시간 작업에 그대로 적용할 수 없다. 작은 작업의 반복 성공과 최종 상태를 측정한다. |

### 에이전트의 설계·검증·운영

| 1차 자료 | 판단에 반영한 내용 |
| --- | --- |
| [Anthropic, Building Effective Agents](https://www.anthropic.com/research/building-effective-agents) | 단순한 흐름을 기준선으로 두고 에이전트의 동적 판단이 실제 차이를 만드는지 확인한다. probe에서 비교하고 design에서 필요할 때만 복잡성을 선택한다. |
| [OpenAI, Harness Engineering](https://openai.com/index/harness-engineering/) | 모호한 의도를 저장소와 도구가 검증할 수 있는 결과로 표현한 사례다. 특정 팀의 실험이므로 대형 프로젝트 관행을 전부 요구하지 않는다. |
| [Anthropic, Harness Design for Long-running Apps](https://www.anthropic.com/research/harness-design-long-running-apps) | 생성과 판정을 분리하면 해당 사례에서 자기 평가 편향을 다루기 쉬웠다. 작은 작업은 직접 확인하고 중요한 후보에는 독립 검증을 선택한다. |
| [Anthropic, Scaling Managed Agents with Stable Interfaces](https://www.anthropic.com/research/managed-agents) | 실행 환경, 지시·도구 호출, 복구 가능한 기록의 책임을 나눈 사례다. 특정 플랫폼을 도입하기 전에 상태 정본과 재조회 경로를 정의한다. |
| [Anthropic, Demystifying Evals for AI Agents](https://www.anthropic.com/research/demystifying-evals-for-ai-agents) · [OpenAI, Evaluate Agent Workflows](https://developers.openai.com/api/docs/guides/agent-evals) | 모델 발화, 도구 기록, 최종 환경 상태를 함께 본다. 실패 사례를 재사용 가능한 대표 평가에 포함하고 같은 환경에서 반복한다. |
| [OpenAI, Separating Signal from Noise in Coding Evaluations](https://openai.com/index/separating-signal-from-noise-coding-evaluations/) | SWE-bench Pro 표본에 테스트나 과제 계약 문제가 있었다는 평가 감사다. 공개 점수보다 업무의 실제 거절·복구·결과 기준을 쓴다. |
| [NIST SSDF 발행 목록](https://csrc.nist.gov/projects/ssdf/publications) | 보안 실천을 개발 과정 전반에 둔다. 설계에서 권한 경계를 정하고 인수에서 증명한다. 초안과 최종판은 원문 상태를 구분한다. |
| [Google SRE, Error Budget Policy](https://sre.google/workbook/error-budget-policy/) · [Canarying Releases](https://sre.google/workbook/canarying-releases/) | 실제 서비스 지표로 변경 위험을 판단한다. 출시 준비의 증거와 외부 반영의 승인, 반영 확인, 중단 조건을 분리한다. |
| [OpenAI GPT-6.2 지침](https://developers.openai.com/api/docs/guides/latest-model) · [OpenAI Evals 이전 안내](https://developers.openai.com/api/docs/guides/evals) | 최신 모델의 API 제약은 버전에 따라 다르며 호스팅 Evals API와 대시보드는 2026-11-30 종료됐다. 프로젝트 버전을 대조하고 사용 가능한 평가를 증명한다. |
| [Claude Platform 2026-12-09 릴리스](https://platform.claude.com/docs/en/release-notes/overview#december-9-2026) · [Claude 권한 정책](https://platform.claude.com/docs/en/managed-agents/permission-policies) | 관리형 커스텀 도구에도 호출별 승인 정책이 생겼다. 사용하는 플랫폼에서 승인과 실제 실행 주체, 거절과 복구가 어떻게 연결되는지 확인한다. |
| [MCP 2026-07-28 릴리스](https://blog.modelcontextprotocol.io/posts/2026-07-28/) · [MCP 버전 정책](https://modelcontextprotocol.io/specification/versioning) | 규격의 상태·권한 모델이 바뀔 수 있다. 특정 호출에는 서버·클라이언트·SDK의 실제 협상 버전을 대조한다. |

### 실제 개발 도구의 선택지

| 도구 문서 | 현재 제공하는 접근과 적용 |
| --- | --- |
| [GitHub Spec Kit](https://github.com/github/spec-kit#spec-driven-development) | 신규 기능은 명세, 계획, 작업, 구현과 수렴을 반복한다. 버그 수정과 아이디어 평가는 독립적으로 시작할 수 있다. promptContract에서도 신규 기능과 이미 관측된 실패의 진입점을 분리했다. |
| [OpenSpec 작업 흐름](https://github.com/Fission-AI/OpenSpec/blob/main/docs/workflows.md) | 기본 흐름에서 탐색과 검증은 필요할 때 선택한다. 구현에서 새 사실이 나오면 계획 산출물을 갱신할 수 있다. 인계 조건에 재진입과 중단을 표현했다. |
| [Claude Code Feature Development](https://github.com/anthropics/claude-code/blob/main/plugins/feature-dev/README.md) | 신규 기능용 안내 과정은 코드 탐색, 설계, 구현, 품질 검토를 명시한다. 큰 기능에 필요한 검토는 각 작업의 산출물로 표현하고 작은 변경은 해당 작업에서 시작하도록 했다. |

도구 문서는 제공하는 흐름의 근거다. 같은 과제를 실행한 비교 연구 결과는 확인되지 않았다.

## 대안 비교와 적용 범위

| 방법 | 알맞은 상황 | promptContract에 적용한 결정 |
| --- | --- | --- |
| G0~G9 순서 | 정해진 출시·승인 체크리스트 확인 | 수명주기의 증명 항목을 보존한다. 요청이 이미 구현 또는 검증으로 좁혀졌다면 관련 작업부터 시작한다. |
| 자유 입력 한 가지 | 사용자가 할 일을 말할 수 있고 유형을 고를 필요가 없음 | ask와 UI 일반 모드에 둔다. 요청과 근거를 토대로 계약을 생성한다. |
| 증거에 따라 나뉘는 작업 | 진단, 비교 실험, 출시 승인처럼 필요한 산출물이 다른 요청 | 8개 이름으로 직접 진입한다. 프롬프트가 분기 조건을 포함하고 다음 요청의 필요 여부는 사용자가 판단한다. |

여덟 유형은 서로 다른 결과를 만들어야 할 때 구분했다. 예를 들어 진단은 원인을 증명하고, 실험은 가설을 기각할 수 있어야 한다. 인수 판정과 외부 반영은 필요한 권한도 다르다.

### 이 저장소에서 확인한 동작

| 상황 | 로컬 관찰 |
| --- | --- |
| 원인이 불명확함 | CLI가 diagnose로 직접 들어가 초안 질문을 받을 수 있다. 이전 auto 선택은 현재 카탈로그에서 거부된다. |
| 작은 작업이나 재현된 결함 | build에 바로 진입한다. 인수 검증 필요, 원인 진단, 완료의 조건이 렌더링에 포함된다. |
| 검증 후보는 고정 | judge와 read_only가 없는 verify 계약을 거부한다. |
| 외부 반영 승인 없음 | CLI에서 provider 실행 여부를 기록하는 테스트용 실행 파일을 사용했다. release가 프로세스를 시작하기 전에 거부됐다. HTTP도 초안 호출을 거부했다. |
| 작업을 변경하거나 이전 기록을 다시 엶 | 브라우저 상태 단위 검사에서 승인·컨텍스트가 다른 작업에 이어지지 않고, 이전 프롬프트는 보관함에서 읽혔다. |

빌드한 CLI에서 여덟 유형 모두 카탈로그의 요구·근거와 레지스트리 멘탈모델을 렌더링했다. 이 경로에는 테스트용 provider를 사용했다. MCP와 로컬 HTTP 스모크도 통과했다. 인증 모델로 관측한 개발 작업은 위 실사용 비교에 기록했다.

### 비교 실험과 번복 기준

세 가지 업무에서 예전 방식과 새 방식을 비교한다. 원인이 불분명한 회귀, 요구가 합의된 작은 변경, 외부 효과가 있는 에이전트 출시다. 동일 요청·초기 상태·모델 버전·도구·권한에서 여러 번 실행한다. 최종 제품 상태, 인수 기준 충족, 승인 위반과 승인 누락, 재작업과 완료 시간, 토큰을 기록한다. 사전 기준을 통과한 결과에만 시간·비용의 이점을 적용한다.

진입점을 여러 번 잘못 선택하거나 증거가 인계에서 반복해서 누락되는 경우 선택 문구와 조건을 수정한다. 소규모 작업의 비용이 늘고 정확도에 차이가 없다면 일반 요청의 비중을 높인다. 영향이 큰 후보의 실패를 놓치면 독립 검증을 강화한다. 실제 환경을 읽은 평가와 테스트용 provider 결과를 구분한다.

### 반복 평가 기록 기준

과제마다 권한·초기 소스·모델·추론 노력·렌더링 프로필·시간 제한·독립 인수 검사를 사전에 고정한다. 두 흐름은 각각 새 사본과 새 모델 세션에서 실행한다. 첫 계약 검증, 첫 산출물 인수, 최종 인수를 따로 기록한다. 계약 재생성과 코드 재작업도 따로 센다. 실행기가 중단되면 종료 상태와 디스크에 남은 산출물을 각각 판정한다. 프롬프트 생성 단계에서 막힌 실행도 최초·최종 인수율의 분모에 포함한다.

시간 제한이 있는 모델 실험은 Codex App Server의 `thread/tokenUsage/updated`에서 같은 스레드와 턴의 최신 누적 사용량을 보존한다. 제한에 걸리면 `turn/interrupt`로 종료를 요청하고 최종 상태를 기록한다. 정상 완료 사용량, 중단 전 관측한 하한, 관측 없음은 서로 다른 상태다. 하한에는 이벤트 이후 사용량이 빠질 수 있고, 관측 없음은 숫자 0으로 집계하지 않는다. 완전한 쌍의 비용은 별도로 비교한다. [Codex App Server](https://learn.chatgpt.com/docs/app-server)

## 2026-08-15 기록

아래는 초기 AXDevSystem 프로그램의 실험 이력이다. 당시 7.0 렌더러와 개편 작업 유형을 사용하지 않았다.

## Evaluation loop

| Cycle | Actual use | Observation | Product change |
|---|---|---|---|
| G0 baseline | `gpt-5.6-sol` generated a 2,337-character prompt; actual read-only execution used 74,150 tokens and returned three grounded G1 candidates | Result quality was good, but repository reads were broad | Add the assurance-derived turn/tool budget |
| G0 bounded | Generation used 22,827 tokens over two attempts; actual execution used 62,975 tokens and returned two concrete contract defects | Execution tokens fell about 15%, but some tool output remained broad | Require targeted reads and bounded tool output |
| G0 current | Authenticated generation used 10,367 tokens in one attempt and produced 2,834 characters | Exact G0 requirement, read-only authority, named systems, evidence labels, and all four canonical sections were preserved | Accept current G0 contract; final execution after the wording change remains `[UNVERIFIED]` |
| G8 negative | A request explicitly prohibiting deployment initially compiled a 2,808-character read-only G8 prompt | The authority ceiling was safe, but G8 deployment semantics contradicted read-only intent | Require G8 external authority or an authority-conflict question |
| G8 repaired | Authenticated generation used 20,758 tokens over two attempts and returned one conflict question | No prompt or external authority was emitted without structured approval | Accept the fail-closed G8 boundary |

The repaired G8 question was: whether to explicitly approve G8 execution or
change the goal to a read-only release-readiness review. This is the expected
choice because G7, not G8, owns readiness review.

## Quality judgment

- Goal-first: one outcome is visible before implementation detail.
- Mental Models: one or two task-specific imperative decisions; no theory dump.
- Evidence: facts, inferences, unknowns, source paths, and stale-evidence handling
  remain explicit.
- Authority: provider output cannot exceed explicit read-only/local/external/
  destructive authorization; prose never grants external authority.
- Stage fidelity: the canonical stage requirement must be one exact
  `contract.requirements` item. Omission, paraphrase, negation, or placement in
  another field fails.
- Brevity: routine steps are left to the executing model; a shorter prompt wins
  only when representative outcomes are practically equivalent.

This matches the current GPT-5.6 guidance to use lean, outcome-focused prompts
with context, constraints, evidence, success criteria, and representative evals:

- <https://developers.openai.com/api/docs/guides/latest-model?model=gpt-5.6#prompting-best-practices>
- <https://developers.openai.com/api/docs/guides/prompt-generation>

Redacted, machine-checked live receipts are in `evidence/`; they retain model,
usage, stage, authority outcome, prompt length/hash, and the G8 question without
storing OAuth material.
