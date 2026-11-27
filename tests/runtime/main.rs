//! Interpreter runtime tests (assignment, arithmetic traps, allocation, logging, uptime).

mod allocate_release_tests;
mod array_bounds_checking_tests;
mod array_indexing_phase2_5_tests;
mod array_operator_tests;
mod assert_tests;
mod assign_tests;
mod compound_assign_tests;
mod division_by_zero_tests;
mod dynamic_array_tests;
mod grow_shrink_tests;
mod jagged_array_tests;
mod ldp0003_ownership_stress_tests;
mod ldp0003_zero_extent_tests;
mod logging_tests;
mod move_on_tests;
mod nan_trapping_tests;
mod optional_array_tests;
mod overflow_tests;
mod ownership_tests;
mod runtime_error_format_tests;
mod static_folding_tests;
mod struct_array_field_tests;
mod struct_layout_tests;
mod unit_query_tests;
mod unsigned_underflow_tests;
mod uptime_tests;
