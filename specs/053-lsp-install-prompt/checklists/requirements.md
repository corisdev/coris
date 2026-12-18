# Specification Quality Checklist: Offer a language server when a file needs one

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-18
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

- Offer vs folder switch: resolved 2026-12-18 (a suggestion; install shared per machine; folders still turn servers on).
- Where folder switches live: done in `019` (user settings, keyed by folder); this spec relies on it.
- Languages: resolved 2026-12-18 (option B; US3 table).
- `PATH`, settings keys and checksums are named because `019` and the constitution (III, IV) already fix them; they are behaviour the user sees, not a chosen design.
- No design screen exists for the offer; request one in `../coris-design` before `/speckit-plan` sets sizes and labels.
- Offer per package, not per server: resolved by /speckit-analyze 2026-12-18 (FR-002, FR-008, SC-005).
