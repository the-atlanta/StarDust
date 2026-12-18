#![feature(decl_macro, macro_metavar_expr)]
#![feature(
    try_blocks, default_field_values, nonpoison_mutex, sync_nonpoison, mapped_lock_guards,
    duration_constants, duration_millis_float, option_get_or_try_insert_with, option_zip,
    option_reduce, map_try_insert, btree_cursors, btree_merge, btree_set_entry, range_intersect,
    sort_floats, iter_map_windows, iter_next_chunk, iter_array_chunks, try_with_capacity,
    iterator_try_collect, iterator_try_reduce, string_replace_in_place, path_absolute_method,
    once_cell_try, once_cell_get_mut, once_cell_try_insert, read_buf, likely_unlikely,
    slice_partial_sort_unstable, thread_sleep_until, future_join, integer_casts,
    integer_widen_truncate, widening_mul, cmp_minmax, vec_push_within_capacity, vec_fallible_shrink,
    allocator_ext, deque_extend_front, vec_deque_iter_as_slices, vec_deque_retain_range,
    vec_deque_extract_if, addr_parse_ascii, io_error_more, seek_stream_len,
    yeet_expr, never_patterns, deref_patterns, postfix_match, mut_ref,
    half_open_range_patterns_in_slices, guard_patterns, loop_match, move_expr,
    explicit_tail_calls, unsafe_fields, inherent_associated_types, associated_type_defaults,
    type_changing_struct_update, derive_from, checked_type_aliases, extern_item_impls,
    extern_item_default_impls, ergonomic_clones, function_arg_const_generics,
    gca_min_const_items, generic_const_items, min_adt_const_params, adt_const_params,
    coroutines, coroutine_trait, fn_traits, unboxed_closures, tuple_trait,
    splat, contracts, profiling_marker_api, error_generic_member_access, maybe_uninit_fill,
    option_array_transpose, option_into_flat_iter, option_reference_flattening, iter_order_by,
    iter_partition_in_place, iter_advance_by, iter_intersperse, iter_is_partitioned,
    split_array, split_as_slice, concat_bytes, string_remove_matches, str_split_remainder,
    str_lines_remainder, path_trailing_sep, fs_media_dirs, move_trait,
    unsafe_binders, non_lifetime_binders, unsized_const_params, ref_pat_eat_one_layer_2024,
    extern_types, field_projections
)]
#![allow(incomplete_features, unused_features)]

pub mod config;
pub mod manager;
pub(crate) mod probe;
pub(crate) mod queue;
pub mod reporter;
pub mod select;
pub mod sink;
pub(crate) mod threads;

#[cfg(feature = "hyperdx")]
pub mod hyperdx;
#[cfg(feature = "rustrak")]
pub mod rustrak;

pub use config::{parse_threshold, BackendKind, LogLevel, TelemetryConfig};
pub use manager::{capture_error, capture_message, flush_current, init, TelemetryHandle};
#[cfg(feature = "hyperdx")]
pub use probe::hyperdx_alive;
#[cfg(feature = "rustrak")]
pub use probe::rustrak_alive;
pub use reporter::{Level, Reporter};
pub use select::{next_backend, ActiveBackend};
pub use sink::set_log_line_sink;
