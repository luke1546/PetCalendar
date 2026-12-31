import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from sitting import cut, move


def tapping(c, sit):
    """The sitting cat without its far front leg, and that leg lifted: two pictures."""
    body = cut(sit, [(110.6, 113), (118, 108.5), (140, 106), (140, 142), (110.6, 142)], .5, keep=False)
    # The lifted leg of drawing 58. Its upper end fades into the shoulder.
    m = Image.new('L', (628, 628))
    d = ImageDraw.Draw(m)
    d.polygon([(x * 4, y * 4) for x, y in [(103, 101), (110, 92), (118, 82), (134, 86), (122, 105), (110, 116), (103, 116)]], fill=255)
    d.ellipse([116.2 * 4, 73.6 * 4, 135.4 * 4, 92 * 4], fill=255)
    m = np.asarray(m.resize((157, 157), Image.LANCZOS).filter(ImageFilter.GaussianBlur(.5))) / 255
    y, x = np.mgrid[:157, :157]
    along = (x - 103) * .72 - (y - 111) * .69            # from the shoulder to the paw
    m = m * np.clip((along + 1) / 6, 0, 1)
    arm = np.asarray(c[58]).copy()
    arm[..., 3] = (arm[..., 3] * m).round()
    return body, move(Image.fromarray(arm, 'RGBA'), 8, 0)
