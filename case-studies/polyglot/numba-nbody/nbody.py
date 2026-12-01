"""A small gravitational N-body simulation with numba kernels: the "original" for this example.
Written the way such code usually is (`** -1.5`, in-place loops, kick-drift-kick leapfrog)."""
import numpy as np
from numba import njit


@njit
def accelerations(pos, mass, eps2, acc):
    n = pos.shape[0]
    for i in range(n):
        acc[i, 0] = 0.0
        acc[i, 1] = 0.0
        acc[i, 2] = 0.0
    for i in range(n):
        for j in range(n):
            if i == j:
                continue
            dx = pos[j, 0] - pos[i, 0]
            dy = pos[j, 1] - pos[i, 1]
            dz = pos[j, 2] - pos[i, 2]
            r2 = dx * dx + dy * dy + dz * dz + eps2
            f = mass[j] * r2 ** -1.5
            acc[i, 0] += f * dx
            acc[i, 1] += f * dy
            acc[i, 2] += f * dz


@njit
def simulate(pos, vel, mass, dt, steps, eps2):
    n = pos.shape[0]
    acc = np.zeros_like(pos)
    accelerations(pos, mass, eps2, acc)
    for _ in range(steps):
        for i in range(n):
            for k in range(3):
                vel[i, k] += 0.5 * dt * acc[i, k]
        for i in range(n):
            for k in range(3):
                pos[i, k] += dt * vel[i, k]
        accelerations(pos, mass, eps2, acc)
        for i in range(n):
            for k in range(3):
                vel[i, k] += 0.5 * dt * acc[i, k]
    return pos, vel


@njit
def energy(pos, vel, mass, eps2):
    n = pos.shape[0]
    e = 0.0
    for i in range(n):
        e += 0.5 * mass[i] * (vel[i, 0] ** 2 + vel[i, 1] ** 2 + vel[i, 2] ** 2)
    for i in range(n):
        for j in range(i + 1, n):
            dx = pos[j, 0] - pos[i, 0]
            dy = pos[j, 1] - pos[i, 1]
            dz = pos[j, 2] - pos[i, 2]
            e -= mass[i] * mass[j] / np.sqrt(dx * dx + dy * dy + dz * dz + eps2)
    return e
