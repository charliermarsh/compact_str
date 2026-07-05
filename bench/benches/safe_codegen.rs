use compact_str::CompactString;
use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion};

const INLINE: &str = "hello world";
const INLINE_MAX: &str = "abcdefghijklmnopqrstuvwx";
const HEAP: &str = "the quick brown fox jumps over the lazy dog and then some";

fn new(c: &mut Criterion) {
    let mut group = c.benchmark_group("new");

    for (name, value) in [
        ("empty", ""),
        ("inline", INLINE),
        ("inline_max", INLINE_MAX),
        ("heap", HEAP),
    ] {
        group.bench_with_input(BenchmarkId::from_parameter(name), value, |b, value| {
            b.iter(|| black_box(CompactString::new(black_box(value))))
        });
    }

    group.finish();
}

fn with_capacity(c: &mut Criterion) {
    let mut group = c.benchmark_group("with_capacity");

    for (name, capacity) in [("zero", 0), ("inline", 24), ("heap", 100)] {
        group.bench_with_input(
            BenchmarkId::from_parameter(name),
            &capacity,
            |b, &capacity| b.iter(|| black_box(CompactString::with_capacity(black_box(capacity)))),
        );
    }

    group.finish();
}

fn as_mut_str(c: &mut Criterion) {
    let mut group = c.benchmark_group("as_mut_str");

    for (name, value) in [("inline", INLINE), ("heap", HEAP)] {
        let mut value = CompactString::new(value);
        group.bench_function(name, |b| {
            b.iter(|| black_box(black_box(&mut value).as_mut_str()).len())
        });
    }

    group.finish();
}

fn default(c: &mut Criterion) {
    c.bench_function("default", |b| {
        b.iter(|| black_box(CompactString::default()))
    });
}

criterion_group!(benches, new, with_capacity, as_mut_str, default);
criterion_main!(benches);
