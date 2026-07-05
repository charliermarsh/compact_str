use compact_str::CompactString;
use criterion::{black_box, criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion};

const INLINE: &str = "hello world";
const INLINE_MAX: &str = "abcdefghijklmnopqrstuvwx";
const HEAP: &str = "the quick brown fox jumps over the lazy dog and then some";

fn construct_and_drop(c: &mut Criterion) {
    let mut group = c.benchmark_group("construct_and_drop");

    for (name, value) in [
        ("empty", ""),
        ("inline", INLINE),
        ("inline_max", INLINE_MAX),
        ("heap", HEAP),
    ] {
        group.bench_with_input(BenchmarkId::from_parameter(name), value, |b, value| {
            b.iter(|| CompactString::new(black_box(value)))
        });
    }

    group.finish();
}

fn drop_only(c: &mut Criterion) {
    let mut group = c.benchmark_group("drop");

    for (name, value) in [("inline", INLINE), ("heap", HEAP)] {
        let value = CompactString::new(value);
        group.bench_with_input(BenchmarkId::from_parameter(name), &value, |b, value| {
            b.iter_batched(
                || value.clone(),
                |value| drop(black_box(value)),
                BatchSize::SmallInput,
            );
        });
    }

    group.finish();
}

fn clone_and_drop(c: &mut Criterion) {
    let mut group = c.benchmark_group("clone_and_drop");

    for (name, value) in [("inline", INLINE), ("heap", HEAP)] {
        let value = CompactString::new(value);
        group.bench_with_input(BenchmarkId::from_parameter(name), &value, |b, value| {
            b.iter(|| black_box(value).clone());
        });
    }

    group.finish();
}

criterion_group!(benches, construct_and_drop, drop_only, clone_and_drop);
criterion_main!(benches);
