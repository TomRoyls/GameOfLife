//! Benchmarks for `render_to_string()` at various sizes.
//!
//! Run with: `cargo bench --bench render`.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion};
use rand::rngs::StdRng;
use rand::SeedableRng;

use conway::{render_to_string, Universe};

fn bench_render(c: &mut Criterion) {
    let mut group = c.benchmark_group("render_to_string");
    for size in [20, 100, 500] {
        let mut rng = StdRng::seed_from_u64(42);
        let u = Universe::random(size, size, 0.3, &mut rng);
        group.bench_with_input(BenchmarkId::from_parameter(size), &size, |b, _| {
            b.iter(|| {
                let s = render_to_string(&u, '#', ' ');
                black_box(s);
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_render);
criterion_main!(benches);
