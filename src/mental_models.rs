use crate::json::JsonValue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MentalModelDefinition {
    pub(crate) id: &'static str,
    pub(crate) source: &'static str,
    pub(crate) name: &'static str,
    pub(crate) principle: &'static str,
    pub(crate) governs: &'static str,
    pub(crate) default_lens: &'static str,
    pub(crate) source_url: &'static str,
    pub(crate) recommended_modes: &'static [&'static str],
    pub(crate) recommended_gates: &'static [&'static str],
    pub(crate) keywords: &'static [&'static str],
}

const REGISTRY: &[MentalModelDefinition] = &[
    MentalModelDefinition {
        id: "agent-native-contract",
        source: "Agent-Native Tool Design — 2026.09",
        name: "Agent-Native Contract Boundary",
        principle: "Expose addressable semantic state and bounded transitions, keep authority external to reasoning, and return evidence sufficient for independent verification and recovery.",
        governs: "The abstraction boundary of agent-facing tools, capabilities, state, effects, evidence, and recovery.",
        default_lens: "What state matters, what bounded transition changes it, what authority permits that change, what evidence proves the outcome, and how can the caller recover?",
        source_url: "docs/AGENT_NATIVE_TOOL_DESIGN.md",
        recommended_modes: &["builder", "sweeper", "maintainer"],
        recommended_gates: &["design", "plan", "build", "verify", "release", "operate"],
        keywords: &[
            "agent-native",
            "agent tool",
            "mcp tool",
            "tool contract",
            "capability discovery",
            "semantic state",
            "stable identity",
            "state transition",
            "receipt",
            "recovery",
            "에이전트 도구",
            "도구 계약",
            "기능 발견",
            "의미 상태",
            "안정 식별자",
            "상태 전이",
            "증거",
            "복구",
        ],
    },
    MentalModelDefinition {
        id: "parnas-information-hiding",
        source: "D. L. Parnas",
        name: "Information Hiding",
        principle: "Hide design decisions that are likely to change independently behind stable, explicit interfaces.",
        governs: "The placement of a responsibility and the direction of dependencies across architecture boundaries.",
        default_lens: "Which decision can change independently, and is it isolated behind one explicit boundary?",
        source_url: "https://dl.acm.org/doi/10.1145/361598.361623",
        recommended_modes: &["builder", "sweeper", "maintainer"],
        recommended_gates: &["design", "plan", "build", "verify"],
        keywords: &[
            "architecture boundary",
            "dependency direction",
            "module boundary",
            "state ownership",
            "persistence boundary",
            "concurrency boundary",
            "information hiding",
            "아키텍처 경계",
            "의존성 방향",
            "모듈 경계",
            "상태 소유권",
            "저장 경계",
            "동시성 경계",
            "책임 경계",
        ],
    },
    MentalModelDefinition {
        id: "dora-small-batches",
        source: "DORA",
        name: "Working in Small Batches",
        principle: "Reduce work to independently completable end-to-end batches so feedback arrives before risk and rework accumulate.",
        governs: "The size and sequencing of implementation or delivery units.",
        default_lens: "What is the smallest end-to-end change that can be implemented and directly verified without inventing a handoff?",
        source_url: "https://dora.dev/capabilities/working-in-small-batches/",
        recommended_modes: &["prototyper", "builder", "sweeper"],
        recommended_gates: &["plan", "build", "release"],
        keywords: &[
            "small batch",
            "vertical slice",
            "incremental delivery",
            "independently deployable",
            "end-to-end unit",
            "작은 배치",
            "수직 단위",
            "점진적 전달",
            "독립 배포",
            "완성 단위",
        ],
    },
    MentalModelDefinition {
        id: "deming-pdsa",
        source: "W. Edwards Deming Institute",
        name: "PDSA Learning Cycle",
        principle: "Treat change as a prediction-bearing experiment: plan, perform, study the observation, and adapt from evidence.",
        governs: "The design and interpretation of an experiment or continuous-improvement loop.",
        default_lens: "What prediction will this change test, what observation would disconfirm it, and what decision follows from the result?",
        source_url: "https://deming.org/explore/pdsa/",
        recommended_modes: &["prototyper", "grower", "maintainer"],
        recommended_gates: &["discover", "define", "operate"],
        keywords: &[
            "experiment hypothesis",
            "falsifiable hypothesis",
            "baseline metric",
            "a/b test",
            "learning loop",
            "실험 가설",
            "반증 가설",
            "기준선 지표",
            "a/b 테스트",
            "학습 루프",
        ],
    },
    MentalModelDefinition {
        id: "sre-error-budget",
        source: "Google SRE",
        name: "Error Budget Policy",
        principle: "Use measured reliability against an agreed SLO to decide whether change risk or reliability work has priority.",
        governs: "The trade-off between delivery pace and reliability risk.",
        default_lens: "Which SLO or reliability limit is closest to breach, and does current evidence permit additional change risk?",
        source_url: "https://sre.google/workbook/error-budget-policy/",
        recommended_modes: &["maintainer", "builder"],
        recommended_gates: &["verify", "release", "operate"],
        keywords: &[
            "slo",
            "error budget",
            "reliability target",
            "incident response",
            "service availability",
            "recovery objective",
            "신뢰성 목표",
            "에러 버짓",
            "장애 대응",
            "서비스 가용성",
            "복구 목표",
        ],
    },
    MentalModelDefinition {
        id: "nist-ssdf",
        source: "NIST SP 800-218",
        name: "Secure Software Development Framework",
        principle: "Integrate risk-based secure-development practices into the relevant lifecycle work instead of deferring security to a final inspection.",
        governs: "The security evidence and controls required at the current lifecycle gate.",
        default_lens: "Which security practice belongs at this lifecycle gate, and what direct evidence will prove it was performed?",
        source_url: "https://csrc.nist.gov/pubs/sp/800/218/final",
        recommended_modes: &["builder", "maintainer"],
        recommended_gates: &[
            "design", "plan", "build", "verify", "release", "operate", "retire",
        ],
        keywords: &[
            "security control",
            "authentication",
            "authorization",
            "secret management",
            "privacy data",
            "threat model",
            "보안 통제",
            "사용자 인증",
            "권한 부여",
            "비밀 관리",
            "개인정보",
            "위협 모델",
        ],
    },
    MentalModelDefinition {
        id: "wcag-testable-accessibility",
        source: "W3C WCAG 2.2",
        name: "Testable Accessibility Criteria",
        principle: "Express accessibility requirements as testable, technology-independent success criteria and combine automation with human evaluation where needed.",
        governs: "The accessibility acceptance evidence for user-facing states and interactions.",
        default_lens: "Which user-facing state or interaction needs a testable accessibility criterion, and what automated plus human evidence is required?",
        source_url: "https://www.w3.org/TR/WCAG22/",
        recommended_modes: &["prototyper", "builder", "sweeper"],
        recommended_gates: &["design", "build", "verify"],
        keywords: &[
            "wcag",
            "accessibility",
            "keyboard navigation",
            "screen reader",
            "color contrast",
            "focus order",
            "접근성",
            "키보드 탐색",
            "스크린리더",
            "색상 대비",
            "초점 순서",
        ],
    },
    MentalModelDefinition {
        id: "govuk-evidence-gate",
        source: "GOV.UK Service Manual",
        name: "Evidence Before the Next Service Gate",
        principle: "Use direct evidence about users, constraints, and outcomes to decide the next lifecycle gate; do not build a service during discovery.",
        governs: "Whether current evidence justifies advancing from problem discovery to solution work.",
        default_lens: "What direct evidence proves the current lifecycle gate, and what must remain unbuilt until that evidence exists?",
        source_url: "https://www.gov.uk/service-manual/agile-delivery/how-the-discovery-phase-works",
        recommended_modes: &["prototyper", "grower"],
        recommended_gates: &["orient", "discover", "define"],
        keywords: &[
            "user research",
            "user need evidence",
            "problem validation",
            "service discovery",
            "discovery evidence",
            "사용자 조사",
            "사용자 필요 근거",
            "문제 검증",
            "서비스 디스커버리",
            "발견 근거",
        ],
    },
    MentalModelDefinition {
        id: "fowler-strangler-fig",
        source: "Martin Fowler",
        name: "Strangler Fig",
        principle: "Modernize a legacy system by replacing one independently releasable responsibility at a time instead of requiring a big-bang rewrite.",
        governs: "The migration boundary and cutover sequence for legacy replacement.",
        default_lens: "Which independently releasable responsibility can replace one legacy path while preserving a reversible cutover?",
        source_url: "https://martinfowler.com/bliki/StranglerFigApplication.html",
        recommended_modes: &["builder", "sweeper", "maintainer"],
        recommended_gates: &["design", "plan", "build", "release", "retire"],
        keywords: &[
            "legacy replacement",
            "incremental migration",
            "system rewrite",
            "cutover plan",
            "strangler fig",
            "레거시 교체",
            "점진적 마이그레이션",
            "시스템 재작성",
            "전환 계획",
            "스트랭글러",
        ],
    },
];

/// Upper bound on explicit selections in one contract.
///
/// The typed contract, the published JSON Schema, and the catalog advertised to
/// providers must agree, so the number is defined once next to the registry it
/// bounds.
pub(crate) const MAX_SELECTED: usize = 5;

/// Number of registered models, so schema surfaces stay derived from the
/// registry instead of restating its size.
pub(crate) fn registry_size() -> usize {
    REGISTRY.len()
}

#[cfg(test)]
pub(crate) fn registry() -> &'static [MentalModelDefinition] {
    REGISTRY
}

pub(crate) fn find(id: &str) -> Option<&'static MentalModelDefinition> {
    REGISTRY.iter().find(|definition| definition.id == id)
}

pub(crate) fn registry_json() -> JsonValue {
    JsonValue::object([
        (
            "format",
            JsonValue::from("prompt-contract-mental-model-registry/1"),
        ),
        (
            "models",
            JsonValue::array(REGISTRY.iter().map(definition_json)),
        ),
        ("maximum_selected", JsonValue::from(MAX_SELECTED as u64)),
    ])
}

fn definition_json(definition: &MentalModelDefinition) -> JsonValue {
    JsonValue::object([
        ("default_lens", JsonValue::from(definition.default_lens)),
        ("governs", JsonValue::from(definition.governs)),
        ("id", JsonValue::from(definition.id)),
        (
            "keywords",
            JsonValue::strings(definition.keywords.iter().copied()),
        ),
        ("name", JsonValue::from(definition.name)),
        ("principle", JsonValue::from(definition.principle)),
        (
            "recommended_gates",
            JsonValue::strings(definition.recommended_gates.iter().copied()),
        ),
        (
            "recommended_modes",
            JsonValue::strings(definition.recommended_modes.iter().copied()),
        ),
        ("source", JsonValue::from(definition.source)),
        ("source_url", JsonValue::from(definition.source_url)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_and_jurisdictions_are_unique() {
        let mut ids = std::collections::BTreeSet::new();
        let mut jurisdictions = std::collections::BTreeSet::new();
        for definition in registry() {
            assert!(ids.insert(definition.id));
            assert!(jurisdictions.insert(definition.governs));
            assert!(!definition.default_lens.trim().is_empty());
            if definition.source_url.starts_with("docs/") {
                let source =
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(definition.source_url);
                assert!(
                    source.is_file(),
                    "missing model source {}",
                    source.display()
                );
            } else {
                assert!(definition.source_url.starts_with("https://"));
            }
        }
    }

    #[test]
    fn registry_json_is_machine_readable() {
        let value = registry_json();
        let object = value.as_object().expect("registry must be an object");
        assert_eq!(
            object.get("format").and_then(JsonValue::as_str),
            Some("prompt-contract-mental-model-registry/1")
        );
    }
}
