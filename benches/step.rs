//! Benchmarks for `Universe::step()` at various sizes.
//!
//! Run with: `cargo bench --bench step`.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion};
use rand::rngs::StdRng;
use rand::SeedableRng;

use conway::Universe;

fn bench_step(c: &mut Criterion) {
    let mut group = c.benchmark_group("step");
    for size in [20, 100, 500] {
        // Seed deterministically so runs are comparable across commits.
        let mut rng = StdRng::seed_from_u64(42);
        let mut u = Universe::random(size, size, 0.3, &mut rng);
        group.bench_with_input(BenchmarkId::from_parameter(size), &size, |b, _| {
            b.iter(|| {
                u.step();
                black_box(&u);
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_step);
criterion_main!(benches);
