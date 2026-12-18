# Specification Quality Checklist: Language Servers

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-12
**Feature**: [spec.md](../spec.md)

## Content Quality

- [x] No implementation details (languages, frameworks, APIs)
- [x] Focused on user value and business needs
- [x] Written for non-technical stakeholders
- [x] All mandatory sections completed

## Requirement Completeness

- [x] No [NEEDS CLARIFICATION] markers remain
- [x] Requirements are testable and unambiguous
- [x] Success criteria are measurable
- [x] Success criteria are technology-agnostic (no implementation details)
- [x] All acceptance scenarios are defined
- [x] Edge cases are identified
- [x] Scope is clearly bounded
- [x] Dependencies and assumptions identified

## Feature Readiness

- [x] All functional requirements have clear acceptance criteria
- [x] User scenarios cover primary flows
- [x] Feature meets measurable outcomes defined in Success Criteria
- [x] No implementation details leak into specification

## Notes

- Clarifications resolved on 2026-12-12 (server download as in Zed, completion at P2, rust-analyzer and taplo built in plus user-declared servers); see the spec's Clarifications section.
- Crate names (`coris_lsp`, `coris_settings`, `coris_ui`) and settings keys appear in Scope and FR-002/FR-018, following the convention of earlier specs in this repo and the constitution (principles I, III, V); they name ownership, not implementation.
- Re-validated on 2026-12-17 after resuming the spec: settings are JSON (`lsp.enabled` in `.coris/settings.json`); trust approval for untrusted folders (FR-026, SC-012) closes the case of a repository that commits a switch or a declared server; Settings › Language servers (User Story 9, FR-027) and palette symbols (User Story 10, FR-028) brought into scope, since `007-settings` and `008-command-palette` defer them here; jumps use `008`'s history of places; "Send to agent" works (FR-029); design reference moved to `7c0beff`. All items still pass.
- 2026-12-17, after reading Zed and Athas: trust as Zed (an untrusted folder runs no server; the dialog's confirm trusts it), replacing the per-program approval; several definitions listed in the Search tab; servers get the login environment. All items still pass.
- Items marked incomplete require spec updates before `/speckit-clarify` or `/speckit-plan`
