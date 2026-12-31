"""Makes cat-clean.png out of the original drawings in desktop/pets.zip: 8 in a row, all standing at the
same height, with clean outlines. After the 64 comes the sitting cat with the head of the walking one,
then one step of the walk, put together by walk.js, and the sitting cat with one front leg lifted: body and leg."""
import io, json, pathlib, subprocess, tempfile, zipfile
import numpy as np
from PIL import Image
from clean import clean
from sitting import sitting
from tapping import tapping
C, GROUND, STEPS = 157, 137, 32
here = pathlib.Path(__file__).resolve().parent
pets = zipfile.ZipFile(here.parent.parent / 'desktop' / 'pets.zip')
atlas = Image.open(io.BytesIO(pets.read('meowser-atlas.png'))).convert('RGBA')
cells = []
for n, f in enumerate(json.loads(pets.read('meowser-frames.json'))['frames']):
    cell = Image.new('RGBA', (C, C))
    x = round(f['x']) - (4 if n == 34 else 0)           # the tail of 34 reaches into 33
    part = atlas.crop((x, f['top'], min(atlas.width, x + (150 if n == 33 else C)), f['clipBottom']))
    cell.paste(part, (0, GROUND - (f['bottom'] - f['top'])))
    cells.append(np.asarray(cell))
done = [Image.fromarray(clean(c), 'RGBA') for c in cells]
# Held up it glances sideways with one eye: both become the round one.
held = np.asarray(done[48]).astype(float)
eye = held.copy()
for y in range(32, 55):
    for x in range(86, 107):
        near = min(1, (y - 31) / 3, (55 - y) / 3, (107 - x) / 2, (x - 85) / 2)
        held[y, x] += (eye[y, 169 - x] - held[y, x]) * near
        inside = 1 - ((x - 97.1) / 5.4) ** 2 - ((y - 43) / 6.4) ** 2
        if inside > 0:                                  # the light falls on both from the same side
            held[y, x] += (eye[y, x - 25] - held[y, x]) * min(1, inside * 4)
held = held.round().astype(np.uint8)
done[48] = Image.fromarray(held, 'RGBA')
done.append(sitting(done))
with tempfile.TemporaryDirectory() as tmp:
    raw, out = pathlib.Path(tmp, 'cells'), pathlib.Path(tmp, 'walk')
    raw.write_bytes(b''.join(c.tobytes() for c in cells))
    subprocess.run(['node', here / 'walk.js', raw, out, str(STEPS)], check=True)
    steps = np.frombuffer(out.read_bytes(), np.uint8).reshape(STEPS, C, C, 4)
done += [Image.fromarray(clean(c, ready=True, face=93), 'RGBA') for c in steps]
done += tapping(done, done[64])
sheet = Image.new('RGBA', (C * 8, C * -(-len(done) // 8)))
for n, c in enumerate(done):
    sheet.paste(c, (n % 8 * C, n // 8 * C))
sheet.save(here / 'cat-clean.png')
