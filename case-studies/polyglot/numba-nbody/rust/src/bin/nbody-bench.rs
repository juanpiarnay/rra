//! Benchmark twin of bench.py: N bodies, S steps, best of 5.
use std::time::Instant;

fn main() {
    let mut out = Vec::new();
    for (n, steps) in [(8usize, 2000u64), (64, 200), (256, 20)] {
        let mut seed = 42u64;
        let mut r = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            #[allow(clippy::cast_precision_loss)]
            let x = (seed >> 11) as f64 / (1u64 << 53) as f64;
            x * 2.0 - 1.0
        };
        let pos0: Vec<[f64; 3]> = (0..n).map(|_| [r(), r(), r()]).collect();
        let vel0: Vec<[f64; 3]> = (0..n).map(|_| [r() * 0.3, r() * 0.3, r() * 0.3]).collect();
        let mass: Vec<f64> = (0..n).map(|_| 0.55 + r() * 0.45).collect();
        let mut best = f64::MAX;
        for _ in 0..5 {
            let (mut p, mut v) = (pos0.clone(), vel0.clone());
            let t = Instant::now();
            nbody_port::simulate(&mut p, &mut v, &mass, 1e-3, steps, 1e-3);
            std::hint::black_box(&p);
            best = best.min(t.elapsed().as_secs_f64());
        }
        out.push(format!("\"{n}x{steps}\": {:.6}", best));
    }
    println!("{{{}}}", out.join(", "));
}
