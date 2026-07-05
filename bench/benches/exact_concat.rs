use compact_str::{CompactString, CompactStringExt};
use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion};

fn exact_concat(c: &mut Criterion) {
    let cases: &[(&str, &[&str])] = &[
        ("two-inline", &["twelve chars", "twelve chars"]),
        (
            "long-then-suffix",
            &[
                "a string that is longer than the inline capacity",
                ".suffix",
            ],
        ),
        (
            "eight-parts",
            &[
                "abcdefgh", "ijklmnop", "qrstuvwx", "yz012345", "6789ABCD", "EFGHIJKL", "MNOPQRST",
                "UVWXYZ!!",
            ],
        ),
    ];

    let mut group = c.benchmark_group("exact_concat");
    for (name, parts) in cases {
        group.bench_with_input(BenchmarkId::new("incremental", name), parts, |b, parts| {
            b.iter(|| black_box(parts.iter().copied()).concat_compact())
        });
        group.bench_with_input(BenchmarkId::new("from_slices", name), parts, |b, parts| {
            b.iter(|| CompactString::from_slices(black_box(parts)))
        });
    }
    group.finish();
}

criterion_group!(benches, exact_concat);
criterion_main!(benches);
