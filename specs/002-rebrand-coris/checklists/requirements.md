# Specification Quality Checklist: Rename the application to Coris

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-11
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

- Accepted exception: the subject of this feature is the names themselves (crates, binary, file
  extension, settings paths), and the audience is the developers of a developer tool. Crate names in
  FR-001 and the `cargo` commands in SC-001 and SC-002 are therefore the observable outcome, not
  implementation choices, and are kept.
- "Kept on purpose" is intentionally empty until implementation; it is the output of SC-003, not an
  open question.
- Iteration 1 found three gaps, fixed in the spec: the user settings path `~/.config/ade/` was not
  covered (added to FR-004); the constitution, which names ADE, was not listed (added to FR-005,
  with the amendment rule in Assumptions); the template's Measurable Outcomes heading and
  Assumptions section were missing (added).
- Verified: design commit `0a29a70` exists in `../coris-design`, and its `brand/` holds 8 SVG files,
  matching User Story 3.
