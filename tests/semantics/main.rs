//! Semantic analysis tests (scopes, assignment, units, warnings, memory safety).

mod alpha_rule_tests;
mod definite_assignment_tests;
mod function_state_isolation_tests;
mod global_borrow_eligibility_tests;
mod lexicon_analysis_tests;
mod lexicon_semantics_tests;
mod memory_safety_tests;
mod reference_semantics_tests;
mod scope_validation_tests;
mod semantic_error_coverage_tests;
mod semantic_type_errors_tests;
mod typed_folding_precision_tests;
mod unused_warnings_tests;
