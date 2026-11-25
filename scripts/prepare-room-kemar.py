#!/usr/bin/env python3
"""Generate the Room interpolation tables from the pinned ADM Core KEMAR data."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import runpy

import numpy as np


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("core", type=Path, help="ADM Core checkout used by the player")
    args = parser.parse_args()
    output = Path(__file__).resolve().parents[1] / "assets/rooms/reference-7x6x3.2-corrected-v1"
    source = args.core / "rust/crates/mradm-dsp/assets"
    prepare = runpy.run_path(str(args.core / "scripts/room/prepare-hrir.py"))
    angles = np.fromfile(source / "kemar_directions.f32le", "<f4").reshape(836, 2)
    az, el = np.radians(angles.astype(np.float64)).T
    directions = np.column_stack((np.cos(el) * np.cos(az), np.cos(el) * np.sin(az), np.sin(el)))
    ir = np.fromfile(source / "kemar_hrirs.f32le", "<f4").reshape(836, 2, 256)
    delays = prepare["estimate_delays"](ir.astype(np.float64))
    spread = math.ceil(float(np.ptp(delays)))
    guard = max(96, 40 + spread)
    assets = {"impulses": dict(file="hrir.f32", dtype="<f4", shape=list(ir.shape),
                               bytes=ir.nbytes, sha256=hashlib.sha256(ir.tobytes()).hexdigest())}
    for key, values, dtype, suffix in [
        ("directions", directions, "<f8", "f64"),
        ("faces", prepare["mesh"](directions), "<u4", "u32"),
        ("delays", delays, "<f8", "f64"),
    ]:
        assets[key] = prepare["asset"](output, f"hrir-{key}.{suffix}", values, dtype)
    manifest = dict(schema="mradm.hrir", version=1, kind="delay-aligned-v1", sample_rate=48000,
                    fractional_taps=81, guard_samples=guard,
                    output_taps=math.ceil((ir.shape[-1] + 40 + guard + spread) / 64) * 64,
                    assets=assets)
    (output / "hrir.json").write_bytes((json.dumps(manifest, indent=2) + "\n").encode())


if __name__ == "__main__":
    main()
