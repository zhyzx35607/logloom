# Current CI recovery browser acceptance

- Acceptance date: 2026-12-16 (UTC).
- Build: `cargo build --release --bin logloom` completed successfully.
- Browser command: `LOGLOOM_BIN=/data/factory-tmp/auto-20261224-logloom-current-rust-failure/cargo-target/release/logloom bash scripts/smoke_current_ci_recovery.sh`; exit code: `0`.
- Result: passed with installed Chromium `159.0.8154.6`. The real service was checked with sanitized temporary logs for unique searches, source and line attribution, context expansion and collapse, switching files, and browser/server errors.
- Evidence: exact command and output in `tests/acceptance/current-ci-recovery.log`; screenshot in `tests/acceptance/current-ci-recovery.png`.
- Limitations: uses local sanitized fixtures and the preinstalled Playwright/Chromium environment; no production logs or downloaded browser were used.
