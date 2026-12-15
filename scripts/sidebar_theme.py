"""Rasterize Sidebar faces at 4x. Hands, readings and dates are drawn by the kernel."""
import math
import random
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter, ImageFont

S = 4


def face(name, height):
    rng = random.Random(71)
    im = Image.new("RGBA", (136*S, height*S))
    d = ImageDraw.Draw(im)

    def box(*args):
        return tuple(round(v*S) for v in args)

    def gradient(y, end, a, b, x=7, right=129):
        for i in range(y*S, end*S):
            t = (i-y*S)/((end-y)*S)
            d.line((x*S, i, right*S, i), tuple(round(u+(v-u)*t) for u,v in zip(a,b)))

    def circle(x,y,r,color):
        d.ellipse(box(x-r,y-r,x+r,y+r),color)

    def point(x,y,r,t):
        return x+r*math.sin(t),y-r*math.cos(t)

    def dial(x,y,r,clock):
        for offset,col in enumerate(["#080a0c","#303134","#494b4d","#252529","#131415","#090909"]):
            circle(x,y,r-offset,col)
        if not clock:
            for offset,col in enumerate(["#73777c","#fff","#bac1c8","#666d77","#23272c"]):
                circle(x,y,r-offset,col)
        for i in range(36):
            v = int(132+116*math.sin(i/35*1.57)**0.45)
            circle(x,y,r-6-i/3,(v+5,v+3,v-7))
        for k in range(60 if clock else 41):
            t = 2*math.pi*(k if clock else k-20)/60
            length = (5 if clock else 4) if k%5==0 else 1.8
            color = "#303033" if clock or k<32 else "#db3213"
            d.line(box(*point(x,y,r-7,t),*point(x,y,r-7-length,t)),color,5 if k%5==0 else 3)
        if clock:
            font = ImageFont.truetype("kernel/assets/arial.ttf",15*S)
            for n in range(1,13):
                d.text(box(*point(x,y,43,n*math.pi/6)),str(n),"#242122",font,anchor="mm")
        gloss = Image.new("RGBA",im.size)
        ImageDraw.Draw(gloss).pieslice(box(x-r+1,y-r+1,x+r-1,y+r-1),208,315,(255,255,255,36))
        im.alpha_composite(gloss)

    if name == "clock_face":
        dial(68,67,62,True)
    if name == "meter_bg":
        dial(101,31,28,False)
        dial(45,54,41,False)
    if name == "calendar_bg":
        d.rounded_rectangle(box(5,13,131,142),3*S,"#161616")
        gradient(14,141,(255,105,0),(196,58,0),6,130)
        d.line(box(7,15,129,15),"#ffb559",3)
        for x in range(12,128,11):
            circle(x,17,3,"#8a3307")
            d.rectangle(box(x-3,4,x+3,18),"#111516")
            gradient(5,17,(120,139,146),(255,255,255),x-2,x+2)
            d.line(box(x-2,7,x+2,7),"white",5)
    if name == "note":
        for i in range(3):
            d.rectangle(box(8+i,7-i,128-i,115-2*i),["#ad924c","#ffeb94","#fffcc1"][i])
        gradient(6,111,(255,255,199),(255,247,155),9,127)
        im = im.rotate(1.6,Image.Resampling.BICUBIC)
    if name in ("weather","palm","sunset"):
        end = 66 if name=="weather" else 99
        d.rounded_rectangle(box(5,4,131,end),4*S,"#172632","#060f17",4)
        d.rounded_rectangle(box(6,5,130,end-1),3*S,"#68899b","#c0d4e2",3)
        if name=="weather":
            gradient(6,64,(65,135,189),(226,244,251))
            for radius in range(24,13,-1):
                v = (24-radius)*10
                circle(31,29,radius,(155+v,193+v//2,220-v))
            circle(31,29,14,"#ffb017")
            circle(31,28,13,"#ffda2a")
            circle(31,25,10,"#fff177")
            for x,y,r in [(18,48,10),(32,42,14),(46,46,12),(59,39,19),(76,36,17),(96,46,15),(116,48,10)]:
                circle(x,y,r,"#e1edf4")
                circle(x,y-3,r-2,"#ffffff")
            gradient(43,64,(247,251,255),(151,190,216))
            im = im.filter(ImageFilter.GaussianBlur(0.65*S))
        else:
            day = name=="palm"
            gradient(7,56,(4,132,198) if day else (61,48,127),(241,255,252) if day else (255,162,66))
            gradient(56,97,(6,146,158) if day else (163,67,84),(212,255,244) if day else (37,27,71))
            if not day:
                circle(80,44,10,"#ffebaa")
                for i in range(140):
                    x,y = rng.gauss(80,6),rng.uniform(56,94)
                    d.line(box(x,y,x+3,y),"#ffb762",2)
            for i in range(280):
                x,y = rng.uniform(8,123),rng.uniform(58,96)
                d.line(box(x,y,x+5,y),"#b8f6ed" if day else "#d38085",1)
            for i in range(38):
                x = 7+3.1*i
                y = 10+0.004*(x-20)**2
                v = rng.randrange(65,155)
                col = (v//2,v,8) if day else "#13122b"
                d.polygon(box(x,y,x+4,y+2,x+11,y+16,x+13,min(96,y+44-i/2),x+7,y+19),col)
                if day:
                    d.line(box(x+2,y+2,x+12,y+31-i/2),"#c0e537",2)
            d.line([box(x,10+0.004*(x-20)**2) for x in range(7,126)],"#374608" if day else "#13122b",9)
            d.rectangle(box(6,6,130,98),outline="#172735",width=5)
    shadow = Image.new("RGBA",im.size)
    shadow.paste((0,4,10,165),(0,2*S,im.width,im.height+2*S),im.getchannel("A"))
    shadow = shadow.filter(ImageFilter.GaussianBlur(2*S))
    shadow.alpha_composite(im)
    return shadow.resize((136,height),Image.Resampling.LANCZOS)


def build(encode):
    for name,h in [("clock_face",136),("weather",70),("calendar_bg",148),("palm",104),
                   ("sunset",104),("note",121),("meter_bg",100)]:
        Path(f"kernel/assets/theme/{name}.qoi").write_bytes(encode(face(name,h)))
