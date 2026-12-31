import numpy as np
from PIL import Image,ImageDraw,ImageFilter
def cut(im,poly,f=1.0,keep=True):
    m=Image.new('L',(628,628),0 if keep else 255);ImageDraw.Draw(m).polygon([(x*4,y*4) for x,y in poly],fill=255 if keep else 0)
    m=m.resize((157,157),Image.LANCZOS).filter(ImageFilter.GaussianBlur(f));a=np.asarray(im).copy();a[...,3]=(a[...,3].astype(float)*np.asarray(m)/255).round();return Image.fromarray(a,'RGBA')
def move(im,dx,dy): return im.transform(im.size,Image.AFFINE,(1,0,-dx,0,1,-dy))
def sitting(c):
    """The sitting body with the head of the walking cat."""
    o=cut(move(c[17],10,0),[(40,62),(100,62),(103,91),(95,95),(94,100),(94,140),(40,140)],.6)
    o=Image.alpha_composite(cut(c[0],[(101,86),(135,86),(135,140),(93.5,140),(93.5,100),(95,93)],.6),o)
    head=cut(c[47],[(93,30),(145,30),(145,92),(131,98),(112,97.5),(100,95),(92,92),(87,84),(84,76),(79,70),(76,66),(84,48)],.6)
    o.alpha_composite(move(head,DX,DY));return o
DX,DY=4,-7
