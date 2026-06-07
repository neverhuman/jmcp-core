# JMCP Core Ops Agent Instructions

This directory owns core CI helpers, security lanes, local proof scripts, and
workflow parity.

- Keep workflow logic in `ops/ci/*.sh`; GitHub Actions should delegate to those scripts.
- Do not put domain, application, adapter, or API runtime behavior under `ops/`.
- Default lanes must be deterministic and local.
- Security and audit receipts belong under `.artifacts/security/` or `target/jankurai/`.
