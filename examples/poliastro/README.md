# poliastro: profiling a numba physics codebase before porting it

Scripts behind the poliastro section of [docs/PLANNING.md](../../docs/PLANNING.md).

```bash
git clone https://github.com/poliastro/poliastro && git -C poliastro checkout 21fd771
pip install numba numpy scipy astropy jplephem
cd poliastro
PYTHONPATH=src python ../examples/poliastro/poli_warm.py         # cold vs warm run
PYTHONPATH=src python ../examples/poliastro/poli_warm_prof.py    # writes poli-warm.csv (steady state)
rra init && rra assess --profile poli-warm.csv && rra plan && rra port --wave 2
```

poliastro is archived and predates astropy 7; `poli_workload.py` shims the one helper it imports that astropy removed.
