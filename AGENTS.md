# Repository policy

- Keep the repository zero-legacy and clean-break: one canonical contract, one
  live provider path, and no compatibility shim, migration layer, or silent
  fallback.
- Use `scripts/verify.sh` for the complete local gate and `scripts/clean.sh`
  for generated build/cache cleanup.
- Do not create, modify or restore `.github/workflows`, GitHub Actions, CI/CD workflows,
  release automation, or other GitHub automation. This repository is verified
  locally only.
- Keep source inputs, generated outputs, and delivery artifacts distinguishable:
  `examples/`, `prompts/`, and `schemas/` are inputs; `dist/` is a package
  output; `target/` and caches are disposable.

This Rust repository builds contract tooling and generated packages on the host. Validate source inputs separately from `dist/` delivery output. Apple, Android, web, and desktop consumers build in their own repositories.

## Rust 안전 검토

공개 계약과 실패·복구 의미를 보존하는 작은 단위로 변경한다. 현재 crate의
`forbid(unsafe_code)` 경계를 유지하고 표준 라이브러리와 기존의 안전한 API를
사용한다. 바깥 의존성의 unsafe 경계를 검토할 때는 실제 고정 버전의 계약과
호출 지점에서 확인한 전제를 연결한다. [Rust Reference](https://doc.rust-lang.org/reference/unsafe-keyword.html) · [Google Rust 안전 검토 가이드](https://github.com/google/rust-skills/blob/main/unsafe_rust_review/SKILL.md)

Use the existing Aside CLI `aside` for browser work. Do not add Playwright or Puppeteer automation.

## 문서·스펙 기준

작업 전 [프로젝트 공통 기준](../../repoMobileModule/MoToolbox/docs/PROJECT_STANDARD.md)을 읽는다.
상대 경로를 사용할 수 없는 호스트에서는 `$MOT_ROOT/docs/PROJECT_STANDARD.md`를 읽는다.
문서 owner: [규범 계약](docs/CONTRACT.md) · [아키텍처](docs/ARCHITECTURE.md) · [로컬 gate](scripts/verify.sh).

## 작업 자원 정리

자신이 연 완료 탭과 작업용 임시물·검증 상태를 직접 정리한다. 보존 범위는 [공통 정리 기준](../../repoMobileModule/MoToolbox/docs/PROJECT_STANDARD.md#작업-자원-정리)을 따른다.
