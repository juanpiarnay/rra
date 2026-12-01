"""A poliastro workload: build orbits and propagate them (high-level API, astropy units).
poliastro is archived and predates astropy 7, so shim the one removed helper it imports."""
import functools, numpy as np
import astropy.coordinates.matrix_utilities as mu
if not hasattr(mu, "matrix_product"):
    mu.matrix_product = lambda *m: functools.reduce(np.matmul, m)
from astropy import units as u
from poliastro.bodies import Earth
from poliastro.twobody import Orbit

for i in range(300):
    o = Orbit.from_classical(Earth, (7000 + i) * u.km, 0.01 * u.one, 30 * u.deg, 0 * u.deg, 0 * u.deg, (i % 360) * u.deg)
    for t in (10, 30, 90):
        o.propagate(t * u.min)
    o.r, o.v, o.period
