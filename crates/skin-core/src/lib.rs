//! Единицы - пиксели модели; Y вверх, подошвы на y=0, персонаж смотрит в +Z,
//! его левая сторона - это +X.

#![feature(
    splat, contracts, portable_simd, float_minimum_maximum, float_mul_add_relaxed, sort_floats,
    range_intersect, iter_map_windows, postfix_match, yeet_expr, mut_ref, deref_patterns,
    never_patterns, half_open_range_patterns_in_slices, move_expr, default_field_values, type_changing_struct_update, derive_from,
    fn_traits, unboxed_closures, tuple_trait, inherent_associated_types, associated_type_defaults, unsafe_fields,
    loop_match, stmt_expr_attributes, guard_patterns, field_projections, generic_const_exprs, gca_min_const_items,
    function_arg_const_generics, min_adt_const_params, adt_const_params, checked_type_aliases, extern_item_impls, extern_item_default_impls,
    coroutines, coroutine_trait, ergonomic_clones, explicit_tail_calls,
    move_trait, non_lifetime_binders, pin_ergonomics, unsafe_binders, unsized_const_params,
    ref_pat_eat_one_layer_2024, unnamed_enum_variants, option_get_or_try_insert_with, option_zip, option_reduce, map_try_insert,
    btree_cursors, btree_merge, btree_set_entry, iter_next_chunk, iter_array_chunks, try_with_capacity,
    iterator_try_collect, iterator_try_reduce, string_replace_in_place, path_absolute_method, async_for_loop, gen_blocks,
    once_cell_try, once_cell_get_mut, once_cell_try_insert, read_buf, likely_unlikely, slice_partial_sort_unstable,
    random, thread_sleep_until, future_join, integer_casts, integer_widen_truncate, widening_mul,
    cmp_minmax, vec_push_within_capacity, vec_fallible_shrink, allocator_ext
)]
#![allow(incomplete_features, unused_features)]

pub mod anim;
pub mod cloth;
pub mod collide;
pub mod markup;
pub mod math;
pub mod pose;
pub mod mesh;
pub mod rig;
pub mod skin;
#[cfg(test)]
mod tests;
