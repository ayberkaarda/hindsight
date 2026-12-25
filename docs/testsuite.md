# Official test suite

Written by `just testsuite-report`; `cargo test` fails if it is out of date.

The suite runs in two versions. 2.0 is the last state before the features of WebAssembly 3.0 were mixed into the files; it covers the supported set best. 3.0 is the state of December 2026.

A directive is skipped only if its module uses a feature outside the supported set, or if it depends on such a module. Single directives that cannot pass for another reason are listed in `crates/hs-vm/tests/spec.rs`. The folders `legacy` and `proposals` are not part of the standard and are not run.

## Version 2.0

- Files: 148, of which 82 ran without a skipped directive
- Passed directives: 28625
- Skipped directives: 25379
- Failed directives: 0

| File | Passed | Skipped | Needs |
|---|---:|---:|---|
| align | 160 | 2 | multibyte array access |
| binary | 128 | 8 | the refusal of a longer number encoding that WebAssembly 3.0 allows |
| binary-leb128 | 89 | 2 | the refusal of a longer number encoding that WebAssembly 3.0 allows |
| data | 59 | 2 | garbage collection |
| elem | 96 | 2 | garbage collection |
| global | 108 | 2 | garbage collection |
| imports | 175 | 3 | multi memory |
| memory | 86 | 2 | multi memory |
| simd_address | 2 | 47 | SIMD |
| simd_align | 34 | 66 | SIMD |
| simd_bit_shift | 15 | 237 | SIMD |
| simd_bitwise | 0 | 169 | SIMD |
| simd_boolean | 4 | 273 | SIMD |
| simd_const | 301 | 456 | SIMD |
| simd_conversions | 30 | 252 | SIMD |
| simd_f32x4 | 8 | 782 | SIMD |
| simd_f32x4_arith | 0 | 1822 | SIMD |
| simd_f32x4_cmp | 6 | 2601 | SIMD |
| simd_f32x4_pmin_pmax | 8 | 3879 | SIMD |
| simd_f32x4_rounding | 16 | 185 | SIMD |
| simd_f64x2 | 0 | 803 | SIMD |
| simd_f64x2_arith | 0 | 1825 | SIMD |
| simd_f64x2_cmp | 6 | 2679 | SIMD |
| simd_f64x2_pmin_pmax | 8 | 3879 | SIMD |
| simd_f64x2_rounding | 16 | 185 | SIMD |
| simd_i16x8_arith | 0 | 194 | SIMD |
| simd_i16x8_arith2 | 2 | 170 | SIMD |
| simd_i16x8_cmp | 0 | 465 | SIMD |
| simd_i16x8_extadd_pairwise_i8x16 | 0 | 21 | SIMD |
| simd_i16x8_extmul_i8x16 | 0 | 117 | SIMD |
| simd_i16x8_q15mulr_sat_s | 0 | 30 | SIMD |
| simd_i16x8_sat_arith | 4 | 218 | SIMD |
| simd_i32x4_arith | 0 | 194 | SIMD |
| simd_i32x4_arith2 | 12 | 137 | SIMD |
| simd_i32x4_cmp | 10 | 465 | SIMD |
| simd_i32x4_dot_i16x8 | 0 | 30 | SIMD |
| simd_i32x4_extadd_pairwise_i16x8 | 0 | 21 | SIMD |
| simd_i32x4_extmul_i16x8 | 0 | 117 | SIMD |
| simd_i32x4_trunc_sat_f32x4 | 0 | 107 | SIMD |
| simd_i32x4_trunc_sat_f64x2 | 0 | 107 | SIMD |
| simd_i64x2_arith | 0 | 200 | SIMD |
| simd_i64x2_arith2 | 0 | 25 | SIMD |
| simd_i64x2_cmp | 0 | 113 | SIMD |
| simd_i64x2_extmul_i32x4 | 0 | 117 | SIMD |
| simd_i8x16_arith | 0 | 131 | SIMD |
| simd_i8x16_arith2 | 6 | 205 | SIMD |
| simd_i8x16_cmp | 0 | 445 | SIMD |
| simd_i8x16_sat_arith | 12 | 202 | SIMD |
| simd_int_to_int_extend | 0 | 253 | SIMD |
| simd_lane | 106 | 369 | SIMD |
| simd_linking | 0 | 3 | SIMD |
| simd_load | 4 | 35 | SIMD |
| simd_load16_lane | 0 | 36 | SIMD |
| simd_load32_lane | 0 | 24 | SIMD |
| simd_load64_lane | 0 | 16 | SIMD |
| simd_load8_lane | 0 | 52 | SIMD |
| simd_load_extend | 6 | 98 | SIMD |
| simd_load_splat | 4 | 122 | SIMD |
| simd_load_zero | 6 | 33 | SIMD |
| simd_select | 0 | 7 | SIMD |
| simd_splat | 1 | 184 | SIMD |
| simd_store | 3 | 25 | SIMD |
| simd_store16_lane | 0 | 36 | SIMD |
| simd_store32_lane | 0 | 24 | SIMD |
| simd_store64_lane | 0 | 16 | SIMD |
| simd_store8_lane | 0 | 52 | SIMD |

## Version 3.0

- Files: 259, of which 72 ran without a skipped directive
- Passed directives: 34993
- Skipped directives: 30433
- Failed directives: 0

| File | Passed | Skipped | Needs |
|---|---:|---:|---|
| address0 | 0 | 92 | multi memory |
| address1 | 0 | 127 | multi memory |
| address64 | 0 | 242 | 64-bit memory |
| align | 163 | 2 | multibyte array access |
| align0 | 0 | 5 | multi memory |
| align64 | 46 | 111 | 64-bit memory |
| array | 1 | 54 | garbage collection |
| array_copy | 0 | 44 | garbage collection |
| array_fill | 0 | 30 | garbage collection |
| array_init_data | 0 | 48 | garbage collection |
| array_init_elem | 0 | 36 | garbage collection |
| array_new_data | 0 | 30 | garbage collection |
| array_new_elem | 0 | 24 | garbage collection |
| binary0 | 2 | 5 | multi memory |
| binary_leb128_64 | 0 | 2 | 64-bit memory |
| br_if | 118 | 1 | function references |
| br_on_cast | 0 | 42 | function references; garbage collection |
| br_on_cast_fail | 0 | 42 | function references; garbage collection |
| br_on_non_null | 0 | 12 | function references |
| br_on_null | 0 | 10 | function references |
| br_table | 26 | 162 | function references |
| bulk64 | 0 | 70 | 64-bit memory |
| call_indirect | 172 | 1 | garbage collection |
| call_indirect64 | 0 | 2 | 64-bit memory |
| call_ref | 0 | 35 | function references |
| cast | 0 | 5 | exceptions |
| data | 63 | 6 | extended const; garbage collection |
| data0 | 5 | 2 | multi memory |
| data1 | 1 | 13 | multi memory |
| data_drop0 | 0 | 11 | multi memory |
| elem | 127 | 34 | extended const; function references; garbage collection |
| endianness64 | 0 | 69 | 64-bit memory |
| exports | 97 | 1 | exceptions |
| exports0 | 4 | 4 | multi memory |
| extern | 0 | 23 | function references; garbage collection |
| float_exprs0 | 0 | 14 | multi memory |
| float_exprs1 | 0 | 3 | multi memory |
| float_memory0 | 0 | 30 | multi memory |
| float_memory64 | 0 | 90 | 64-bit memory |
| func | 186 | 1 | function references |
| global | 52 | 72 | extended const; function references; garbage collection |
| i16x8_relaxed_q15mulr_s | 0 | 3 | SIMD |
| i31 | 2 | 71 | garbage collection |
| i32x4_relaxed_trunc | 0 | 1 | SIMD |
| i8x16_relaxed_swizzle | 0 | 6 | SIMD |
| imports | 159 | 62 | exceptions |
| imports0 | 0 | 8 | multi memory |
| imports1 | 0 | 5 | multi memory |
| imports2 | 8 | 12 | multi memory |
| imports3 | 0 | 10 | multi memory |
| imports4 | 0 | 16 | multi memory |
| instance | 0 | 23 | function references; several newer features |
| linking | 122 | 52 | exceptions; function references |
| linking0 | 3 | 3 | multi memory; the result of a skipped module (multi memory) |
| linking1 | 0 | 14 | multi memory |
| linking2 | 0 | 11 | multi memory |
| linking3 | 5 | 9 | multi memory |
| load0 | 0 | 3 | multi memory |
| load1 | 2 | 16 | multi memory; the result of a skipped module (multi memory) |
| load2 | 0 | 38 | multi memory |
| load64 | 14 | 84 | 64-bit memory |
| local_init | 0 | 10 | function references |
| local_tee | 97 | 1 | function references |
| memory-multi | 0 | 6 | multi memory |
| memory64 | 10 | 59 | 64-bit memory |
| memory64-imports | 8 | 70 | 64-bit memory |
| memory_copy0 | 0 | 29 | multi memory |
| memory_copy1 | 0 | 14 | multi memory |
| memory_copy64 | 3864 | 586 | 64-bit memory |
| memory_copy_mixed | 6 | 37 | several newer features |
| memory_fill0 | 0 | 16 | multi memory |
| memory_fill64 | 1 | 99 | 64-bit memory |
| memory_grow | 0 | 51 | multi memory |
| memory_grow64 | 0 | 54 | 64-bit memory |
| memory_init0 | 0 | 13 | multi memory |
| memory_init64 | 2 | 248 | 64-bit memory |
| memory_redundancy64 | 0 | 8 | 64-bit memory |
| memory_size0 | 0 | 8 | multi memory |
| memory_size1 | 0 | 15 | multi memory |
| memory_size2 | 0 | 21 | multi memory |
| memory_size_import | 0 | 7 | multi memory |
| memory_trap0 | 0 | 14 | multi memory |
| memory_trap1 | 0 | 168 | multi memory |
| memory_trap64 | 0 | 172 | 64-bit memory |
| ref | 0 | 13 | function references |
| ref_as_non_null | 0 | 7 | function references |
| ref_cast | 0 | 56 | garbage collection |
| ref_eq | 0 | 89 | function references; garbage collection |
| ref_is_null | 2 | 20 | function references |
| ref_null | 0 | 34 | garbage collection |
| ref_test | 0 | 77 | garbage collection |
| relaxed_dot_product | 0 | 12 | SIMD |
| relaxed_laneselect | 0 | 12 | SIMD |
| relaxed_madd_nmadd | 0 | 20 | SIMD |
| relaxed_min_max | 0 | 25 | SIMD |
| return_call | 0 | 53 | function references; tail call |
| return_call_indirect | 12 | 72 | function references; garbage collection; tail call |
| return_call_ref | 0 | 53 | function references |
| select | 156 | 1 | function references |
| simd_address | 2 | 47 | SIMD |
| simd_align | 34 | 66 | SIMD |
| simd_bit_shift | 15 | 237 | SIMD |
| simd_bitwise | 0 | 169 | SIMD |
| simd_boolean | 4 | 273 | SIMD |
| simd_const | 302 | 456 | SIMD |
| simd_conversions | 30 | 252 | SIMD |
| simd_f32x4 | 8 | 782 | SIMD |
| simd_f32x4_arith | 0 | 1822 | SIMD |
| simd_f32x4_cmp | 6 | 2601 | SIMD |
| simd_f32x4_pmin_pmax | 8 | 3879 | SIMD |
| simd_f32x4_rounding | 16 | 185 | SIMD |
| simd_f64x2 | 0 | 803 | SIMD |
| simd_f64x2_arith | 0 | 1825 | SIMD |
| simd_f64x2_cmp | 6 | 2679 | SIMD |
| simd_f64x2_pmin_pmax | 8 | 3879 | SIMD |
| simd_f64x2_rounding | 16 | 185 | SIMD |
| simd_i16x8_arith | 0 | 194 | SIMD |
| simd_i16x8_arith2 | 2 | 170 | SIMD |
| simd_i16x8_cmp | 0 | 465 | SIMD |
| simd_i16x8_extadd_pairwise_i8x16 | 0 | 21 | SIMD |
| simd_i16x8_extmul_i8x16 | 0 | 117 | SIMD |
| simd_i16x8_q15mulr_sat_s | 0 | 30 | SIMD |
| simd_i16x8_sat_arith | 4 | 218 | SIMD |
| simd_i32x4_arith | 0 | 194 | SIMD |
| simd_i32x4_arith2 | 12 | 137 | SIMD |
| simd_i32x4_cmp | 10 | 465 | SIMD |
| simd_i32x4_dot_i16x8 | 0 | 32 | SIMD |
| simd_i32x4_extadd_pairwise_i16x8 | 0 | 21 | SIMD |
| simd_i32x4_extmul_i16x8 | 0 | 117 | SIMD |
| simd_i32x4_trunc_sat_f32x4 | 0 | 107 | SIMD |
| simd_i32x4_trunc_sat_f64x2 | 0 | 107 | SIMD |
| simd_i64x2_arith | 0 | 200 | SIMD |
| simd_i64x2_arith2 | 0 | 25 | SIMD |
| simd_i64x2_cmp | 0 | 113 | SIMD |
| simd_i64x2_extmul_i32x4 | 0 | 117 | SIMD |
| simd_i8x16_arith | 0 | 131 | SIMD |
| simd_i8x16_arith2 | 6 | 205 | SIMD |
| simd_i8x16_cmp | 0 | 445 | SIMD |
| simd_i8x16_sat_arith | 12 | 202 | SIMD |
| simd_int_to_int_extend | 0 | 253 | SIMD |
| simd_lane | 106 | 369 | SIMD |
| simd_linking | 0 | 3 | SIMD |
| simd_load | 4 | 35 | SIMD |
| simd_load16_lane | 0 | 36 | SIMD |
| simd_load32_lane | 0 | 24 | SIMD |
| simd_load64_lane | 0 | 16 | SIMD |
| simd_load8_lane | 0 | 52 | SIMD |
| simd_load_extend | 6 | 98 | SIMD |
| simd_load_splat | 4 | 122 | SIMD |
| simd_load_zero | 6 | 33 | SIMD |
| simd_memory-multi | 0 | 1 | several newer features |
| simd_select | 0 | 7 | SIMD |
| simd_splat | 1 | 184 | SIMD |
| simd_store | 3 | 25 | SIMD |
| simd_store16_lane | 2 | 36 | SIMD |
| simd_store32_lane | 2 | 24 | SIMD |
| simd_store64_lane | 2 | 16 | SIMD |
| simd_store8_lane | 2 | 52 | SIMD |
| start0 | 0 | 9 | multi memory |
| store0 | 0 | 5 | multi memory |
| store1 | 8 | 5 | multi memory |
| store2 | 2 | 23 | multi memory |
| struct | 2 | 29 | garbage collection |
| table | 24 | 22 | function references |
| table-sub | 2 | 1 | function references |
| table64 | 2 | 12 | 64-bit memory |
| table_copy64 | 1684 | 44 | 64-bit memory |
| table_copy_mixed | 0 | 4 | 64-bit memory |
| table_fill64 | 9 | 71 | 64-bit memory |
| table_get64 | 0 | 11 | 64-bit memory |
| table_grow64 | 0 | 27 | 64-bit memory |
| table_init | 790 | 2 | garbage collection |
| table_init64 | 790 | 98 | 64-bit memory; garbage collection |
| table_set64 | 0 | 19 | 64-bit memory |
| table_size64 | 0 | 37 | 64-bit memory |
| tag | 0 | 15 | exceptions; garbage collection |
| throw | 0 | 13 | exceptions |
| throw_ref | 0 | 22 | exceptions |
| traps0 | 0 | 15 | multi memory |
| try_table | 1 | 72 | exceptions; function references |
| type-canon | 0 | 2 | garbage collection |
| type-equivalence | 2 | 30 | function references; garbage collection |
| type-rec | 0 | 27 | function references; garbage collection |
| type-subtyping | 0 | 136 | garbage collection |
| unreached-invalid | 119 | 7 | function references |
| unreached-valid | 3 | 11 | function references |
| utf8-invalid-encoding | 185 | 1 | a stricter parser of the text format, which is a test tool here |
