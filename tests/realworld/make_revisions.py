"""Make revised copies of a real plan with known edits and presentation changes.
Usage: python3 -I make_revisions.py <plan image> <outdir>

The edit positions are for the 500 x 500 villa plan used on 2026-12-29 (see
docs/BENCHMARKS.md); adjust them for another plan. The plan itself is third-party
material and is not in this repository."""
import sys, json, math
from PIL import Image, ImageDraw

src, out = sys.argv[1], sys.argv[2]
im = Image.open(src).convert('RGB')
W, H = im.size

def fill_like(img, box, sample):
    """Paint box with the colour found at `sample` (erases ink, keeps the room fill)."""
    d = ImageDraw.Draw(img)
    d.rectangle(box, fill=img.getpixel(sample))

def edits(img):
    """Apply known edits; return truth boxes (x0,y0,x1,y1) in original pixels with descriptions."""
    img = img.copy()
    d = ImageDraw.Draw(img)
    truth = []
    # 1. New partition wall inside the salon (dark line).
    d.line([(95, 395), (175, 395)], fill=(60, 60, 60), width=4)
    truth.append(((93, 392, 177, 398), "added wall in salon"))
    # 2. Remove the WC fixtures in the small bathroom next to the office (paint with floor colour).
    fill_like(img, (372, 300, 398, 318), (385, 322))
    truth.append(((372, 300, 398, 318), "fixture area erased"))
    # 3. Change the salon dimension text: paste the dining-room dimension over it.
    patch = img.crop((392, 410, 462, 428))
    fill_like(img, (100, 412, 170, 428), (135, 440))
    img.paste(patch, (100, 411))
    truth.append(((100, 410, 172, 429), "salon dimension changed"))
    # 4. Move the bathtub in the lower bathroom 12 px to the right.
    tub = img.crop((388, 175, 425, 195))
    fill_like(img, (388, 175, 425, 195), (430, 168))
    img.paste(tub, (400, 175))
    truth.append(((388, 175, 437, 195), "patch moved 12 px"))
    # 5. Close the door opening into the living hall (wall segment drawn over it).
    d.rectangle((150, 228, 176, 234), fill=(70, 70, 70))
    truth.append(((148, 226, 178, 236), "wall segment added"))
    return img, truth

def present(img, angle_deg, shift, scale, quality, name, truth):
    """Rotate about the centre, shift, scale; write JPEG; map truth boxes."""
    w2, h2 = round(W * scale), round(H * scale)
    a = math.radians(angle_deg)
    # forward map: p' = s R (p - c) + c*s + shift
    cx, cy = W / 2, H / 2
    def fwd(x, y):
        dx, dy = x - cx, y - cy
        return (scale * (math.cos(a) * dx - math.sin(a) * dy) + cx * scale + shift[0],
                scale * (math.sin(a) * dx + math.cos(a) * dy) + cy * scale + shift[1])
    # inverse for PIL (output -> input)
    ca, sa = math.cos(a), math.sin(a)
    # input = R^-1 ((out - shift - c*s)/s) + c
    A = ca / scale; B = sa / scale
    coeffs = (A, B, -A * (cx * scale + shift[0]) - B * (cy * scale + shift[1]) + cx,
              -B, A, B * (cx * scale + shift[0]) - A * (cy * scale + shift[1]) + cy)
    outimg = img.transform((w2, h2), Image.AFFINE, coeffs, resample=Image.BICUBIC, fillcolor=(255, 255, 255))
    path = f"{out}/{name}.jpg"
    outimg.save(path, quality=quality, dpi=(72 * scale, 72 * scale))
    boxes = []
    for (x0, y0, x1, y1), desc in truth:
        pts = [fwd(x, y) for x, y in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]]
        xs, ys = [p[0] for p in pts], [p[1] for p in pts]
        boxes.append({"desc": desc, "box": [min(xs), min(ys), max(xs), max(ys)]})
    return path, boxes

edited, truth = edits(im)
im.save(f"{out}/original.png", dpi=(72, 72))
cases = {}
for name, base, tr, angle, shift, scale, q in [
    ("same-shifted", im, [], 0.6, (7, -5), 1.0, 85),
    ("same-rescaled", im, [], -0.4, (4, 6), 1.3, 85),
    ("edited-plain", edited, truth, 0.0, (0, 0), 1.0, 95),
    ("edited-shifted", edited, truth, 0.6, (7, -5), 1.0, 85),
    ("edited-rescaled", edited, truth, -0.4, (4, 6), 1.3, 85),
]:
    path, boxes = present(base, angle, shift, scale, q, name, tr)
    cases[name] = {"path": path, "truth": boxes, "scale": scale}
json.dump(cases, open(f"{out}/cases.json", "w"), indent=1)
print("ok", list(cases))
