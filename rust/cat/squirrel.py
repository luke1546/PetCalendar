"""Makes squirrel.png for the app out of the original drawings in desktop/pets.zip, as bake.py does for the cat:
clean outlines, and tail, body and legs apart so that each can move by itself."""
import io, json, pathlib, sys, zipfile
import cv2
import numpy as np
from PIL import Image
from clean import clean
W, H, MIDDLE, GROUND, STEPS = 176, 172, 88, 166, 32
LINE = (84, 47, 34)
here = pathlib.Path(__file__).resolve().parent
pets = zipfile.ZipFile(here.parent.parent / 'desktop' / 'pets.zip')
atlas = np.asarray(Image.open(io.BytesIO(pets.read('meowser-squirrel-atlas.png'))).convert('RGBA'))
Y, X = np.mgrid[0:H, 0:W].astype(np.float32)

# ---- The drawings, all standing at the same place ----
cells = []
for f in json.loads(pets.read('meowser-squirrel-frames.json'))['frames']:
    left = max(0, int(f['clipX']))
    right, top = min(atlas.shape[1], int(f['clipX'] + f['clipWidth'])), int(f['top'])
    part = atlas[top:int(f['clipBottom']), left:right]
    x, y = round(left - f['x'] - 96 + MIDDLE), GROUND - (int(f['bottom']) - top)
    cell = np.zeros((H, W, 4), np.float32)
    cell[y:y + part.shape[0], max(0, x):x + part.shape[1]] = part[:, max(0, -x):W - x]
    cell[..., :3] *= cell[..., 3:] / 255
    cells.append(cell)


def area(points, soft=.8):
    """What lies within some points, from 0 to 1."""
    m = np.zeros((H * 4, W * 4), np.uint8)
    cv2.fillPoly(m, [(np.array(points, np.float32) * 4).round().astype(np.int32)], 255)
    m = m.reshape(H, 4, W, 4).mean((1, 3)).astype(np.float32) / 255
    return cv2.GaussianBlur(m, (0, 0), soft) if soft else m


def finish(cell, face=None):
    return clean(cell.clip(0, 255), ready=True, face=face)


def over(below, above):
    return above + below * (1 - above[..., 3:] / 255)


def hidden(cell, seen, room):
    """Goes on with a part below what covers it, in the colors at its edge."""
    solid = ((seen > .97) & (cell[..., 3] > 250)).astype(np.uint8)
    solid = cv2.erode(solid, np.ones((5, 5)))
    _, near = cv2.distanceTransformWithLabels(1 - solid, cv2.DIST_L2, 5, labelType=cv2.DIST_LABEL_PIXEL)
    colors = np.zeros((near.max() + 1, 4), np.float32)
    colors[near[solid > 0]] = cell[solid > 0]
    more = cv2.GaussianBlur(colors[near], (0, 0), 2.5)
    return over(more * room[..., None], cell * seen[..., None])


# ---- Sitting: the left edge of head and back, from the ear down; then the top of the head ----
SEATS = {
    0: ([(80, 47), (79, 56), (81, 75), (78, 88), (77, 100), (74, 107), (62, 119), (59, 128), (59, 146), (64, 156), (66, 162)], [(84, 40)]),
    21: ([(87, 42), (87, 62), (80, 76), (77, 90), (78, 100), (66, 106), (58, 118), (57, 132), (57, 146), (61, 156), (63, 162)], [(90, 36)]),
    17: ([(92, 52), (90, 66), (80, 80), (75, 92), (77, 101), (64, 108), (57, 118), (54, 132), (56, 148), (60, 156), (62, 162)], [(96, 44)]),
    18: ([(89, 53), (88, 68), (79, 82), (75, 92), (76, 101), (65, 106), (57, 117), (56, 132), (56, 146), (61, 156), (63, 162)], [(93, 47)]),
    19: ([(91, 63), (90, 76), (79, 88), (73, 102), (71, 108), (60, 118), (57, 130), (56, 144), (60, 156), (62, 162)], [(95, 58)]),
    20: ([(88, 63), (86, 76), (76, 92), (71, 102), (70, 104), (59, 114), (55, 128), (55, 144), (60, 156), (62, 162)], [(92, 57)]),
    57: ([(69, 46), (69, 58), (69, 72), (68, 88), (70, 98), (72, 101), (60, 110), (57, 122), (56, 140), (60, 156), (62, 162)],
         [(73, 40), (78, 40), (84, 47), (92, 42)]),
    58: ([(82, 46), (82, 60), (78, 70), (74, 84), (75, 98), (64, 108), (58, 120), (57, 134), (57, 146), (61, 156), (63, 162)],
         [(86, 40), (91, 40), (96, 48), (102, 46)]),
    59: ([(68, 50), (68, 60), (71, 72), (69, 84), (70, 98), (62, 108), (57, 120), (55, 134), (55, 146), (60, 156), (62, 162)],
         [(72, 43), (76, 43), (83, 49), (92, 43)]),
    60: ([(80, 48), (80, 60), (77, 72), (74, 86), (76, 98), (64, 108), (58, 120), (57, 134), (57, 146), (61, 156), (63, 162)],
         [(84, 42), (89, 42), (95, 49), (102, 46)]),
}


def seat(n):
    edge, top = SEATS[n]
    last = top[-1]
    return area([*edge, (66, 172), (176, 172), (176, 0), (last[0] + 2, 0), *top[::-1]])


bodies = [finish(cells[n] * seat(n)[..., None]) for n in SEATS]
# One tail for all of them, from the drawing that hides the least of it.
covered = seat(19)
covered = np.where((Y > 92) & (Y < 132), cv2.dilate(covered, np.ones((1, 17), np.uint8)), covered)   # without the stripes of the back
room = area([(x + 22, y) for x, y in SEATS[19][0]] + [(x - 14, y) for x, y in SEATS[19][0]][::-1]) * covered
room *= cv2.erode((cells[19][..., 3] > 250).astype(np.uint8), np.ones((5, 5)))
room = np.maximum(room, area([(52, 138), (76, 138), (78, 157), (59, 155.5), (54, 152)]) * covered)     # its root
sit_tail = finish(hidden(cells[19], 1 - covered, room))

# ---- Walking ----
w = cells[8]
BACK = [(85, 91), (76, 93), (66, 98), (56, 106), (48, 117), (43, 126), (39, 133)]
tail_part = area([(0, 0), (96, 0), (92, 60), (86, 91), *BACK[1:], (30, 140), (0, 140)])
room = area([*BACK, (48, 140), (62, 122), (78, 110), (90, 104)]) * (1 - tail_part)
walk_tail = finish(hidden(w, tail_part, room))
# The body ends above the legs, with a line below it.
under = [(36, 140), (39, 147), (46, 152), (54, 154), (64, 152), (80, 150.5), (97, 150.5), (108, 151), (120, 150), (131, 148), (134, 140)]
trunk = area([*under, (176, 130), (176, 0), (92, 0), (88, 91), *BACK], .5)
body = w * trunk[..., None]
edge = np.zeros((H * 4, W * 4), np.uint8)
cv2.polylines(edge, [(np.array(under[1:], np.float32) * 4).astype(np.int32)], False, 255, 6, cv2.LINE_AA)
edge = edge.reshape(H, 4, W, 4).mean((1, 3)).astype(np.float32) / 255
solid = np.dstack([np.full((H, W), v, np.float32) for v in (*LINE, 255)])
body = over(body, solid * edge[..., None])
light = lambda c: c[..., 0] * .3 + c[..., 1] * .59 + c[..., 2] * .11
coat = cv2.erode(((body[..., 3] > 250) & (light(body) > 100)).astype(np.uint8), np.ones((3, 3))).astype(np.float32)
coat = cv2.GaussianBlur(coat, (0, 0), 1) * ((150 - Y) / 5).clip(0, 1)


class Leg:
    """A drawn leg. The paw moves as it is; what is above it slants, up to a hip that stays."""
    def __init__(self, points, hip, ankle, top=None):
        self.hip, self.ankle, self.top = hip, ankle, top
        self.src = w * area(points)[..., None]

    def at(self, dx, up):
        ankle = self.ankle
        sy = np.where(Y >= ankle - up, Y + up, self.hip + (Y - self.hip) * (ankle - self.hip) / (ankle - up - self.hip))
        u = ((sy - self.hip) / (ankle - self.hip)).clip(0, 1)
        lean = (u + u * u * (3 - 2 * u)) / 2
        sx = X - dx * lean
        if self.top:
            sy = np.maximum(sy, self.top)
        o = cv2.remap(self.src, sx.astype(np.float32), sy.astype(np.float32), cv2.INTER_LINEAR, borderValue=0)
        o[Y < self.hip] = 0
        return o


hind = Leg([(41, 127), (36, 136), (28, 150), (28, 170), (52, 170), (52, 157), (62, 153), (72, 145), (76, 134), (66, 126), (46, 123)], 127, 153)
fore = Leg([(94, 126), (96, 149), (102, 160), (104, 170), (121, 170), (121, 158), (117.5, 150), (117, 132), (112, 124)], 126, 153)
far_hind = Leg([(63, 153), (82, 152), (86, 170), (60, 170)], 138, 155, 155)
far_fore = Leg([(120, 151), (135, 146), (142, 170), (121.5, 170)], 134, 154, 153)
STRIDE, DUTY = 26, .56


def paw(part):
    part %= 1
    if part < DUTY:
        return STRIDE / 2 - STRIDE * part / DUTY, 0
    u = (part - DUTY) / (1 - DUTY)
    return -STRIDE / 2 + STRIDE * (u - np.sin(2 * np.pi * u) / (2 * np.pi) * .75), 6 * np.sin(np.pi * u) ** 1.2


def step(part):
    # Where the paws are drawn, and the middle of where they go.
    o = np.zeros((H, W, 4), np.float32)
    for leg, drawn, middle, when in ((far_hind, 72, 63, .5), (far_fore, 129, 121, .06)):
        d, up = paw(part + when)
        o = over(o, leg.at(middle - drawn + d, up))
    o = over(o, body)
    for leg, drawn, middle, when in ((hind, 42, 48, 0), (fore, 113, 111, .56)):
        d, up = paw(part + when)
        c = leg.at(middle - drawn + d, up)
        # No outline where the leg lies on the coat.
        dark = ((128 - light(c) * 255 / np.maximum(c[..., 3], 1)) / 25).clip(0, 1)
        o = over(o, c * (1 - dark * coat)[..., None])
    return o


steps = [finish(step(n / STEPS), 125) for n in range(STEPS)]
WHOLE = [24, 32, 33, 34, 35, 36, 40, 41, 44, 45, 47, 48]
done = [*bodies, sit_tail, walk_tail, *steps, *(finish(cells[n]) for n in WHOLE)]
sheet = np.zeros((H * -(-len(done) // 8), W * 8, 4), np.uint8)
for n, c in enumerate(done):
    sheet[n // 8 * H:n // 8 * H + H, n % 8 * W:n % 8 * W + W] = c
Image.fromarray(sheet).save(sys.argv[1] if len(sys.argv) > 1 else here.parent / 'app' / 'src' / 'pets' / 'squirrel.png', optimize=True)
print(len(done), sheet.shape)
