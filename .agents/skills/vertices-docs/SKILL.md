---
name: vertices-docs
description: Review documentation impact whenever editing Vertices SDK code, firmware adapters, contracts, CLI flags, examples, tooling or benchmarks. Suggest concrete documentation changes during code review and keep the website and agent guides aligned with implementation.
---

Inspect the actual diff including staged and new files. Trace behavior to tests and public entry points.
For each user-visible change, name the affected page and section and suggest the new wording or example.
Update those sources in the same change when authorized. Preserve a review-only request as suggestions.

- Wire layout, limits and Merkle behavior affect docs/batch.md, Rustdoc, fixtures and the browser example.
- Signing, provisioning and ingestion affect docs/hybrid.md, docs/security.md and docs/agents.md.
- CLI and command changes affect README.md, docs/quickstart.md, docs/agents.md and tests/batch_demo.py.
- Storage traits, checkpoint semantics and C journal changes affect docs/storage.md, docs/batch.md, docs/embedded.md and tests/journal.c. Keep reset guarantees accurate for each profile.
- Evidence export, storage and retrieval affect docs/publication.md, docs/observation-flow.md and the matching diagrams in docs/site/diagrams.py.
- FFI, platforms and measurements affect headers, docs/embedded.md and docs/benchmarks.md. Distinguish board data from host and emulator results.

Review related diagrams in docs/site and executable examples. Keep public API comments close to code.
Register new guides in docs/site/build.py. Edit source Markdown only, never generated pages or agent exports.
Run relevant tests and `just docs check` in the Nix shell. Report checks, remaining suggestions and
any documentation intentionally unchanged. For internal-only changes briefly explain why no guide changed.

Apply the [commit workflow](../../../AGENTS.md#commit-workflow) at each feature
boundary so its guides, examples and tests ship with the behavior they describe.
