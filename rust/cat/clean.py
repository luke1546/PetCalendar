"""Cleans a drawing: smooth outlines without the brown fringe; eyes, nose and mouth stay crisp."""
import cv2
import numpy as np
UP = 3


def clean(cell, ready=False, face=None):
    """RGBA in and out. `ready`: the colors are premultiplied already.
    `face`: only above this row the crisp parts are kept."""
    a = cell.astype(np.float32)
    if not ready:
        a[..., :3] *= a[..., 3:] / 255
    h, w = a.shape[:2]
    big = cv2.resize(a.round().astype(np.uint8), (w * UP, h * UP), interpolation=cv2.INTER_CUBIC)

    def median(size, blur):
        o = cv2.medianBlur(cv2.medianBlur(big, size), size)
        return cv2.GaussianBlur(o.astype(np.float32), (0, 0), blur)
    soft, crisp = median(11, 1.0), median(5, .7)
    # Deep inside, where the face is, less is smoothed.
    solid = np.where(big[..., 3] > 128, 255, 0).astype(np.uint8)
    deep = cv2.GaussianBlur(cv2.erode(solid, np.ones((19, 19))).astype(np.float32), (0, 0), 3)[..., None] / 255
    if face:
        deep[face * UP:] = 0
    o = soft * (1 - deep) + crisp * deep
    # The fringe: half-seen brown around the dark line.
    alpha = o[..., 3:] / 255
    t = np.clip((alpha - .42) / .4, 0, 1)
    t = t * t * (3 - 2 * t)
    color = np.where(alpha > .02, o[..., :3] / np.maximum(alpha, .02), 0).clip(0, 255)
    o = np.dstack([color * t, t * 255]).reshape(h, UP, w, UP, 4).mean((1, 3))
    alpha = o[..., 3:]
    o[..., :3] = np.where(alpha > 0, o[..., :3] * 255 / np.maximum(alpha, 1e-6), 0)
    return o.clip(0, 255).round().astype(np.uint8)
