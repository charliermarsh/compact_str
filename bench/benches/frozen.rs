use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use compact_str::{CompactString, FrozenCompactString, FROZEN_INLINE_CAPACITY};
use criterion::{
    black_box, criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion, Throughput,
};

// 31/32 (96.875%) of these Ruff-shaped names fit in FrozenCompactString's inline storage. This
// approximates the 97.3% <=15-byte share observed across Ruff's Python corpus.
const RUFF_NAMES: [&str; 32] = [
    "self",
    "cls",
    "__init__",
    "name",
    "value",
    "annotation",
    "body",
    "range",
    "target",
    "iterator",
    "module",
    "symbol",
    "binding",
    "scope",
    "expression",
    "statement",
    "decorator_list",
    "returns",
    "arguments",
    "keywords",
    "defaults",
    "identifier",
    "qualified_name",
    "is_async",
    "type_params",
    "context",
    "generator",
    "comprehension",
    "attribute",
    "imported_name",
    "resolved",
    "very_long_generated_identifier_name",
];

const DENSE_NAMES: usize = 64 * 1024;
const LONG_NAME: &str = "a_generated_symbol_name_that_requires_shared_heap_storage";

fn compact_dense() -> Vec<CompactString> {
    RUFF_NAMES
        .into_iter()
        .cycle()
        .take(DENSE_NAMES)
        .map(CompactString::new)
        .collect()
}

fn frozen_dense() -> Vec<FrozenCompactString> {
    RUFF_NAMES
        .into_iter()
        .cycle()
        .take(DENSE_NAMES)
        .map(FrozenCompactString::new)
        .collect()
}

fn frozen_compact_string(c: &mut Criterion) {
    assert_eq!(
        RUFF_NAMES
            .iter()
            .filter(|name| name.len() <= FROZEN_INLINE_CAPACITY)
            .count(),
        31
    );

    let mut construct = c.benchmark_group("frozen/construct_mixed_names");
    construct.throughput(Throughput::Elements(RUFF_NAMES.len() as u64));
    construct.bench_function("compact", |b| {
        b.iter(|| RUFF_NAMES.map(|name| CompactString::new(black_box(name))))
    });
    construct.bench_function("frozen", |b| {
        b.iter(|| RUFF_NAMES.map(|name| FrozenCompactString::new(black_box(name))))
    });
    construct.finish();

    let compact = compact_dense();
    let frozen = frozen_dense();

    let mut traverse = c.benchmark_group("frozen/traverse_dense_names");
    traverse.throughput(Throughput::Elements(DENSE_NAMES as u64));
    traverse.bench_function("compact", |b| {
        b.iter(|| {
            black_box(&compact).iter().fold(0usize, |total, name| {
                total.wrapping_add(name.as_str().len())
            })
        })
    });
    traverse.bench_function("frozen", |b| {
        b.iter(|| {
            black_box(&frozen).iter().fold(0usize, |total, name| {
                total.wrapping_add(name.as_str().len())
            })
        })
    });
    traverse.finish();

    let mut hash = c.benchmark_group("frozen/hash_dense_names");
    hash.throughput(Throughput::Elements(DENSE_NAMES as u64));
    hash.bench_function("compact", |b| {
        b.iter(|| {
            let mut hasher = DefaultHasher::new();
            for name in black_box(&compact) {
                name.hash(&mut hasher);
            }
            hasher.finish()
        })
    });
    hash.bench_function("frozen", |b| {
        b.iter(|| {
            let mut hasher = DefaultHasher::new();
            for name in black_box(&frozen) {
                name.hash(&mut hasher);
            }
            hasher.finish()
        })
    });
    hash.finish();

    let compact_rhs = compact_dense();
    let frozen_rhs = frozen_dense();
    let mut equality = c.benchmark_group("frozen/eq_dense_names");
    equality.throughput(Throughput::Elements(DENSE_NAMES as u64));
    equality.bench_function("compact", |b| {
        b.iter(|| {
            black_box(&compact)
                .iter()
                .zip(black_box(&compact_rhs))
                .filter(|(left, right)| left == right)
                .count()
        })
    });
    equality.bench_function("frozen", |b| {
        b.iter(|| {
            black_box(&frozen)
                .iter()
                .zip(black_box(&frozen_rhs))
                .filter(|(left, right)| left == right)
                .count()
        })
    });
    equality.finish();

    let compact_long = CompactString::new(LONG_NAME);
    let frozen_long = FrozenCompactString::new(LONG_NAME);
    let mut clone = c.benchmark_group("frozen/clone_long");
    clone.bench_with_input(
        BenchmarkId::new("compact", LONG_NAME.len()),
        &compact_long,
        |b, value| b.iter(|| black_box(value).clone()),
    );
    clone.bench_with_input(
        BenchmarkId::new("frozen", LONG_NAME.len()),
        &frozen_long,
        |b, value| b.iter(|| black_box(value).clone()),
    );
    clone.finish();

    let mut drop_long = c.benchmark_group("frozen/drop_long");
    drop_long.bench_function("compact", |b| {
        b.iter_batched(|| compact_long.clone(), drop, BatchSize::SmallInput)
    });
    drop_long.bench_function("frozen", |b| {
        b.iter_batched(|| frozen_long.clone(), drop, BatchSize::SmallInput)
    });
    drop_long.finish();
}

criterion_group!(benches, frozen_compact_string);
criterion_main!(benches);
