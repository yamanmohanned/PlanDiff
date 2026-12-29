"""Compare each case with the original via the CLI and score against the truth.
Usage: python3 -I score.py <cases.json> <plandiff cli> <original image> [out dir]"""
import json, subprocess, sys, time
cases = json.load(open(sys.argv[1]))
cli = sys.argv[2]
base = sys.argv[3]
from PIL import Image
cases_w = Image.open(base).size[0]
for name, c in cases.items():
    out = f"{sys.argv[4] if len(sys.argv) > 4 else 'realworld-out'}/{name}"
    t = time.time()
    r = subprocess.run([cli, "compare", base, c["path"], "--out", out], capture_output=True, text=True)
    dt = time.time() - t
    if r.returncode:
        print(name, "FAILED", r.stderr[-400:]); continue
    res = json.load(open(f"{out}/result.json"))
    # Truth is in revised-image pixels at the image's native resolution; the engine works at 150 dpi.
    k = res["revised"]["width_px"] / (cases_w * c["scale"])
    truth = [[v * k for v in t["box"]] for t in c["truth"]]
    def hit(a, b, pad=6):
        return not (a["x1"] < b[0] - pad or a["x0"] > b[2] + pad or a["y1"] < b[1] - pad or a["y0"] > b[3] + pad)
    found = [any(hit(ch["bounds_revised"], tb) for ch in res["changes"]) for tb in truth]
    false = [ch for ch in res["changes"] if not any(hit(ch["bounds_revised"], tb) for tb in truth)]
    reg = res["registration"]
    print(f"{name}: {len(res['changes'])} changes, truth found {sum(found)}/{len(truth)}, false {len(false)}, "
          f"reg {reg['quality']} scale {reg['scale']:.4f} rot {reg['rotation_deg']:.3f} resid {reg['median_residual_px']:.2f}/{reg['p90_residual_px']:.2f}, "
          f"authoritative {res['authoritative']}, {dt:.2f} s")
    for i, (f, t) in enumerate(zip(found, c["truth"])):
        if not f: print("   missed:", t["desc"])
    for ch in false[:8]:
        b = ch["bounds_revised"]; print(f"   false {ch['category']} at {b['x0']:.0f},{b['y0']:.0f} {b['x1']-b['x0']:.0f}x{b['y1']-b['y0']:.0f}")
    for w in res["warnings"]: print("   warning:", w[:140])
