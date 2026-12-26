# Specification Quality Checklist: See what a folder brings before trusting it

**Purpose**: Validate specification completeness and quality before proceeding to planning
**Created**: 2026-12-26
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

- File names of the agents (`CLAUDE.md`, `.mcp.json`), names of Coris's crates and settings, and the quality gates (SC-001) appear on purpose: they are what the user's project holds and the repository's spec convention.
- The kinds of FR-002 come from the agents' documentation; the plan checks them against the versions in use.
- The points under Clarifications were chosen by the author of the spec; the user has not confirmed them yet.
- No screens are drawn yet. They must be drawn in `../shoal-design` and the spec's Design reference filled in before the plan.
