//! Rust port of `nbody.py` (numba kernels). Same loop order and the same operations,
//! so IEEE-754 results can be bit-identical: `x ** -1.5` → `powf(-1.5)` (both call libm `pow`),
//! `x ** 2` → `x * x` (numba lowers integer powers to multiplication).

/// A 3-vector.
pub type V3 = [f64; 3];

/// Pairwise softened gravity.
#[cfg(not(feature = "fast"))]
pub fn accelerations(pos: &[V3], mass: &[f64], eps2: f64, acc: &mut [V3]) {
    let n = pos.len();
    for a in acc.iter_mut() {
        *a = [0.0; 3];
    }
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            let dx = pos[j][0] - pos[i][0];
            let dy = pos[j][1] - pos[i][1];
            let dz = pos[j][2] - pos[i][2];
            let r2 = dx * dx + dy * dy + dz * dz + eps2;
            let f = mass[j] * r2.powf(-1.5);
            acc[i][0] += f * dx;
            acc[i][1] += f * dy;
            acc[i][2] += f * dz;
        }
    }
}

/// "Idiomatic, faster" rewrite a human would be tempted to write: visit each pair once
/// (Newton's third law) and replace `pow(r2, -1.5)` by `1 / (r2 * sqrt(r2))`.
/// Mathematically identical, not bit-identical: summation order and rounding change.
#[cfg(feature = "fast")]
pub fn accelerations(pos: &[V3], mass: &[f64], eps2: f64, acc: &mut [V3]) {
    let n = pos.len();
    for a in acc.iter_mut() {
        *a = [0.0; 3];
    }
    for i in 0..n {
        for j in i + 1..n {
            let d = [pos[j][0] - pos[i][0], pos[j][1] - pos[i][1], pos[j][2] - pos[i][2]];
            let r2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2] + eps2;
            let inv = 1.0 / (r2 * r2.sqrt());
            for k in 0..3 {
                acc[i][k] += mass[j] * inv * d[k];
                acc[j][k] -= mass[i] * inv * d[k];
            }
        }
    }
}

/// Kick-drift-kick leapfrog, in place.
pub fn simulate(pos: &mut [V3], vel: &mut [V3], mass: &[f64], dt: f64, steps: u64, eps2: f64) {
    let n = pos.len();
    let mut acc = vec![[0.0; 3]; n];
    accelerations(pos, mass, eps2, &mut acc);
    for _ in 0..steps {
        for i in 0..n {
            for k in 0..3 {
                vel[i][k] += 0.5 * dt * acc[i][k];
            }
        }
        for i in 0..n {
            for k in 0..3 {
                pos[i][k] += dt * vel[i][k];
            }
        }
        accelerations(pos, mass, eps2, &mut acc);
        for i in 0..n {
            for k in 0..3 {
                vel[i][k] += 0.5 * dt * acc[i][k];
            }
        }
    }
}

/// Total energy (kinetic + softened potential).
#[must_use]
pub fn energy(pos: &[V3], vel: &[V3], mass: &[f64], eps2: f64) -> f64 {
    let n = pos.len();
    let mut e = 0.0;
    for i in 0..n {
        e += 0.5 * mass[i] * (vel[i][0] * vel[i][0] + vel[i][1] * vel[i][1] + vel[i][2] * vel[i][2]);
    }
    for i in 0..n {
        for j in i + 1..n {
            let dx = pos[j][0] - pos[i][0];
            let dy = pos[j][1] - pos[i][1];
            let dz = pos[j][2] - pos[i][2];
            e -= mass[i] * mass[j] / (dx * dx + dy * dy + dz * dz + eps2).sqrt();
        }
    }
    e
}
