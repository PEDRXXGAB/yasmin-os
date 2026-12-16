#!/usr/bin/env python3
import os, math, struct, zlib
from PIL import Image, ImageDraw, ImageFilter, ImageChops

LANCZOS = getattr(Image, "Resampling", Image).LANCZOS

def encode_qoi(img: Image.Image) -> bytes:
    rgba = img.convert("RGBA")
    w, h = rgba.size
    raw = rgba.tobytes()
    out = bytearray(b"qoif")
    out += struct.pack(">IIBB", w, h, 4, 0)
    index = [(0, 0, 0, 0)] * 64
    pr, pg, pb, pa = 0, 0, 0, 255
    run = 0
    total = w * h * 4
    for i in range(0, total, 4):
        r, g, b, a = raw[i], raw[i + 1], raw[i + 2], raw[i + 3]
        if r == pr and g == pg and b == pb and a == pa:
            run += 1
            if run == 62 or i + 4 == total:
                out.append(0xC0 | (run - 1))
                run = 0
        else:
            if run > 0:
                out.append(0xC0 | (run - 1))
                run = 0
            hidx = (r * 3 + g * 5 + b * 7 + a * 11) % 64
            if index[hidx] == (r, g, b, a):
                out.append(hidx)
            else:
                index[hidx] = (r, g, b, a)
                if a == pa:
                    out.append(0xFE)
                    out.extend((r, g, b))
                else:
                    out.append(0xFF)
                    out.extend((r, g, b, a))
            pr, pg, pb, pa = r, g, b, a
    out.extend(b"\x00\x00\x00\x00\x00\x00\x00\x01")
    return bytes(out)

def find_asset(base_path: str):
    for ext in ("png", "jpg", "jpeg", "bmp", "ico", "webp"):
        p = f"{base_path}.{ext}"
        if os.path.isfile(p):
            return p
    return None

def bezier_pts(p0, p1, p2, p3, steps=48):
    pts = []
    for i in range(steps + 1):
        t = i / steps
        u = 1.0 - t
        x = u*u*u*p0[0] + 3*u*u*t*p1[0] + 3*u*t*t*p2[0] + t*t*t*p3[0]
        y = u*u*u*p0[1] + 3*u*u*t*p1[1] + 3*u*t*t*p2[1] + t*t*t*p3[1]
        pts.append((x, y))
    return pts

def make_vista_aurora_wallpaper() -> Image.Image:
    # Wallpaper Windows Vista Aurora autentico (foto 1: topo azul-esmeralda profundo,
    # onda luminosa lima/turquesa embaixo e feixes diagonais sedosos!)
    w, h = 640, 400
    img = Image.new("RGBA", (w, h), (3, 48, 66, 255))
    px = img.load()
    for y in range(h):
        ty = y / (h - 1)
        for x in range(w):
            tx = x / (w - 1)
            r = int(4 + tx * 8 + (ty ** 1.6) * 26)
            g = int(52 + (1 - tx) * 26 + (ty ** 1.1) * 92)
            b = int(76 + tx * 82 + (ty ** 1.2) * 52)
            px[x, y] = (min(255, r), min(255, g), min(255, b), 255)

    # 1. Grande onda luminosa lima-esmeralda na metade inferior esquerda
    w1 = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d1 = ImageDraw.Draw(w1)
    curve_gold = bezier_pts((0, 238), (185, 258), (370, 326), (640, 388), 44)
    d1.polygon(curve_gold + [(640, 400), (0, 400)], fill=(198, 228, 56, 230))
    w1 = w1.filter(ImageFilter.GaussianBlur(radius=34))
    img = Image.alpha_composite(img, w1)

    # 2. Velo ciano/turquesa brilhante cruzando da direita-centro para a base
    w2 = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d2 = ImageDraw.Draw(w2)
    top_edge = bezier_pts((0, 330), (220, 195), (440, 90), (640, 28), 44)
    bot_edge = bezier_pts((640, 235), (420, 295), (210, 360), (0, 400), 44)
    d2.polygon(top_edge + bot_edge, fill=(18, 174, 178, 175))
    w2 = w2.filter(ImageFilter.GaussianBlur(radius=28))
    img = Image.alpha_composite(img, w2)

    # 3. Brilho ciano claro no canto inferior direito e sombra azul profunda no topo
    w3 = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d3 = ImageDraw.Draw(w3)
    d3.ellipse([330, 210, 740, 480], fill=(74, 212, 244, 175))
    d3.ellipse([-90, -100, 290, 190], fill=(6, 98, 74, 175))
    w3 = w3.filter(ImageFilter.GaussianBlur(radius=46))
    img = Image.alpha_composite(img, w3)

    # 4. Feixes diagonais caracteristicos do Vista Aurora (cruzando esquerda->base e direita->centro)
    beams = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    db = ImageDraw.Draw(beams)
    b1 = bezier_pts((-20, 20), (80, 120), (190, 230), (310, 410), 50)
    b2 = bezier_pts((-20, 70), (65, 160), (165, 260), (260, 410), 50)
    b3 = bezier_pts((650, 120), (540, 220), (460, 310), (380, 410), 50)
    b4 = bezier_pts((180, 385), (340, 310), (500, 240), (650, 145), 50)
    db.line(b1, fill=(138, 244, 184, 130), width=14)
    db.line(b2, fill=(198, 255, 196, 110), width=8)
    db.line(b3, fill=(120, 238, 226, 135), width=11)
    db.line(b4, fill=(176, 250, 255, 130), width=9)
    beams_soft = beams.filter(ImageFilter.GaussianBlur(radius=10))
    img = Image.alpha_composite(img, beams_soft)

    crisp = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    dc = ImageDraw.Draw(crisp)
    dc.line(b1, fill=(216, 255, 226, 90), width=2)
    dc.line(b3, fill=(210, 255, 248, 95), width=2)
    crisp = crisp.filter(ImageFilter.GaussianBlur(radius=1.5))
    img = Image.alpha_composite(img, crisp)

    return img.resize((1280, 800), LANCZOS)

def make_vista_start_orb(logo_src: Image.Image, active=False) -> Image.Image:
    size = 200
    orb = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    shadow = Image.new("RGBA", orb.size)
    ImageDraw.Draw(shadow).ellipse((10, 15, 190, 196), fill=(0, 0, 0, 145))
    orb = Image.alpha_composite(orb, shadow.filter(ImageFilter.GaussianBlur(7)))

    draw = ImageDraw.Draw(orb)
    draw.ellipse((12, 12, 188, 188), fill=(14, 20, 30, 255))
    draw.ellipse((16, 16, 184, 184), fill=(168, 194, 215, 255) if active else (103, 119, 137, 255))
    mask = Image.new("L", orb.size)
    ImageDraw.Draw(mask).ellipse((20, 20, 180, 180), fill=255)
    face = Image.new("RGBA", orb.size)
    face_draw = ImageDraw.Draw(face)
    for y in range(size):
        light = max(0, 95 - y)
        c = ((25 + light // 5, 39 + light // 5, 68 + light // 4)
             if active else (20 + light // 12, 25 + light // 11, 37 + light // 10))
        face_draw.line((0, y, size - 1, y), fill=(*c, 255))
    orb.paste(face, (0, 0), mask)

    if active:
        glow = Image.new("RGBA", orb.size)
        ImageDraw.Draw(glow).ellipse((29, 103, 171, 181), fill=(111, 173, 255, 155))
        glow = glow.filter(ImageFilter.GaussianBlur(17))
        glow.putalpha(ImageChops.multiply(glow.getchannel("A"), mask))
        orb = Image.alpha_composite(orb, glow)

    logo = logo_src.resize((138, 138), LANCZOS)
    orb.alpha_composite(logo, (31, 31))

    if active:
        specular = Image.new("RGBA", orb.size)
        ImageDraw.Draw(specular).ellipse((24, 19, 176, 89), fill=(224, 238, 255, 87))
        specular = specular.filter(ImageFilter.GaussianBlur(4))
        specular.putalpha(ImageChops.multiply(specular.getchannel("A"), mask))
        orb = Image.alpha_composite(orb, specular)

    return orb.resize((40, 40), LANCZOS)

def make_nav_orb(direction: str, enabled: bool) -> Image.Image:
    S = 104
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    c_rim = (28, 72, 118, 255) if enabled else (112, 134, 154, 215)
    c_bot = (22, 108, 186, 255) if enabled else (136, 160, 182, 205)
    c_top = (128, 208, 252, 255) if enabled else (206, 222, 236, 215)
    d.ellipse([6, 6, S - 6, S - 6], fill=c_rim)
    d.ellipse([10, 10, S - 10, S - 10], fill=(236, 248, 255, 235))
    d.ellipse([14, 14, S - 14, S - 14], fill=c_bot)

    gl = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(gl).ellipse([18, 12, S - 18, 56], fill=c_top)
    gl = gl.filter(ImageFilter.GaussianBlur(radius=3))
    m = Image.new("L", (S, S), 0)
    ImageDraw.Draw(m).ellipse([14, 14, S - 14, S - 14], fill=255)
    gl.putalpha(ImageChops.multiply(gl.split()[3], m))
    img = Image.alpha_composite(img, gl)

    d = ImageDraw.Draw(img)
    if direction == "back":
        d.line([(68, 52), (34, 52)], fill=(255, 255, 255, 255), width=9)
        d.line([(34, 52), (52, 34)], fill=(255, 255, 255, 255), width=9)
        d.line([(34, 52), (52, 70)], fill=(255, 255, 255, 255), width=9)
    else:
        d.line([(36, 52), (70, 52)], fill=(255, 255, 255, 220), width=9)
        d.line([(70, 52), (52, 34)], fill=(255, 255, 255, 220), width=9)
        d.line([(70, 52), (52, 70)], fill=(255, 255, 255, 220), width=9)
    return img.resize((26, 26), LANCZOS)

def make_vista_computer_3d(size: int) -> Image.Image:
    # Icone classico de Computador do Windows Vista (foto 1 e foto 2: torre prata atras + monitor azul brilhante 3D!)
    S = 256
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    sh = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(sh).ellipse([34, 184, 224, 226], fill=(0, 0, 0, 95))
    sh = sh.filter(ImageFilter.GaussianBlur(radius=10))
    img = Image.alpha_composite(img, sh)

    d = ImageDraw.Draw(img)
    # Torre prata em perspectiva a esquerda
    d.polygon([(22, 68), (84, 48), (84, 186), (22, 174)], fill=(212, 222, 232, 255), outline=(108, 122, 138, 255), width=4)
    d.polygon([(84, 48), (112, 56), (112, 180), (84, 186)], fill=(156, 170, 186, 255), outline=(108, 122, 138, 255), width=4)
    d.polygon([(32, 80), (74, 68), (74, 86), (32, 96)], fill=(142, 158, 176, 255))
    d.ellipse([48, 114, 62, 128], fill=(66, 206, 255, 255))

    # Pedestal prata 3D do monitor
    d.ellipse([104, 174, 212, 206], fill=(224, 234, 244, 255), outline=(120, 136, 154, 255), width=4)
    d.polygon([(144, 152), (174, 152), (178, 186), (140, 186)], fill=(182, 196, 212, 255), outline=(116, 132, 150, 255), width=3)

    # Moldura prata/branca em perspectiva 3D do monitor LCD Vista
    d.polygon([(74, 40), (232, 54), (232, 168), (74, 154)], fill=(238, 245, 252, 255), outline=(112, 132, 154, 255), width=4)
    # Tela azul vibrante Vista
    d.polygon([(86, 52), (220, 64), (220, 154), (86, 142)], fill=(14, 92, 228, 255), outline=(36, 72, 144, 255), width=3)
    # Reflexo luminoso diagonal na tela
    d.polygon([(88, 54), (190, 62), (138, 114), (88, 98)], fill=(104, 198, 255, 165))
    d.polygon([(88, 140), (156, 116), (218, 152)], fill=(54, 172, 252, 120))
    return img.resize((size, size), LANCZOS)

os.makedirs("kernel/assets/theme", exist_ok=True)

# 1. Wallpaper Aurora Vista
wp_path = find_asset("theme/wallpaper")
wp = Image.open(wp_path).convert("RGBA").resize((1280, 800), LANCZOS) if wp_path else make_vista_aurora_wallpaper()
with open("kernel/assets/theme/wallpaper.qoi", "wb") as f: f.write(encode_qoi(wp))

with open("kernel/assets/theme/wallpaper_preview.qoi", "wb") as f:
    f.write(encode_qoi(wp.resize((320, 200), LANCZOS)))

# 2. Logo original roxo/rosa do Yasmin OS + Vista Start Orb 3D
logo_path = find_asset("theme/logo")
base_logo = Image.open(logo_path).convert("RGBA")
for active, name in [(False, "start_orb"), (True, "start_orb_active")]:
    with open(f"kernel/assets/theme/{name}.qoi", "wb") as f:
        f.write(encode_qoi(make_vista_start_orb(base_logo, active)))
for name, sz in [("logo_boot", 176), ("logo_big", 68), ("logo_orb", 42), ("logo_mini", 16)]:
    with open(f"kernel/assets/theme/{name}.qoi", "wb") as f: f.write(encode_qoi(base_logo.resize((sz, sz), LANCZOS)))

# Store small previews for the personalization grid. Full-size JPGs stay intact.
from pathlib import Path
for source in Path("kernel/assets/wallpapers/vista-beta").glob("windows_vista_beta_*.jpg"):
    with Image.open(source) as original:
        face = original.convert("RGB")
        face.thumbnail((1280, 800), LANCZOS)
        source.with_suffix(".qoz").write_bytes(zlib.compress(encode_qoi(face), 9))
        face.thumbnail((320, 200), LANCZOS)
        source.with_suffix(".qoi").write_bytes(encode_qoi(face))

# 3. Gadgets da Sidebar e botões de navegação
from sidebar_theme import build as build_sidebar
build_sidebar(encode_qoi)
with open("kernel/assets/theme/nav_back.qoi", "wb") as f: f.write(encode_qoi(make_nav_orb("back", True)))
with open("kernel/assets/theme/nav_fwd.qoi", "wb") as f: f.write(encode_qoi(make_nav_orb("fwd", False)))

# 4. Icones 32-bit RGBA reais do Windows Vista/7
def make_firefox_icon(size=46):
    img = Image.new("RGBA", (128, 128), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # Globo azul/roxo interno
    d.ellipse([20, 20, 108, 108], fill=(32, 92, 214, 255), outline=(92, 168, 255, 255), width=4)
    d.ellipse([30, 28, 86, 84], fill=(64, 148, 248, 180))
    # Cauda e corpo da raposa em laranja/dourado/vermelho Firefox
    d.pieslice([10, 10, 118, 118], start=115, end=335, fill=(255, 118, 24, 255))
    d.pieslice([16, 16, 112, 112], start=150, end=295, fill=(255, 182, 46, 255))
    d.ellipse([26, 26, 102, 102], fill=(42, 74, 188, 255))
    # Orelha e focinho da raposa no canto superior direito
    d.polygon([(72, 16), (104, 22), (96, 56)], fill=(255, 134, 28, 255))
    d.polygon([(80, 32), (112, 48), (88, 72)], fill=(255, 196, 62, 255))
    d.ellipse([48, 44, 86, 82], fill=(74, 164, 255, 190))
    return img.resize((size, size), LANCZOS)

with open("kernel/assets/theme/icon_computer.qoi", "wb") as f: f.write(encode_qoi(make_vista_computer_3d(48)))
with open("kernel/assets/theme/icon_firefox.qoi", "wb") as f: f.write(encode_qoi(make_firefox_icon(46)))
for name, sz in [
    ("recycle", 46), ("console", 46), ("notepad", 46), ("drive", 44),
    ("folder", 20), ("file", 20), ("browser", 46), ("control", 46), ("winapp", 46),
]:
    p = find_asset(f"theme/icons/{name}")
    im = Image.open(p).convert("RGBA").resize((sz, sz), LANCZOS)
    with open(f"kernel/assets/theme/icon_{name}.qoi", "wb") as f: f.write(encode_qoi(im))

for mini_name in ("console", "browser", "control", "winapp"):
    p_m = find_asset(f"theme/icons/{mini_name}")
    im_m = Image.open(p_m).convert("RGBA").resize((18, 18), LANCZOS)
    with open(f"kernel/assets/theme/icon_{mini_name}_mini.qoi", "wb") as f: f.write(encode_qoi(im_m))


def make_yasmin_icon(kind, size):
    """Small original Aero-style symbols on a supersampled canvas."""
    im = Image.new("RGBA", (96, 96))
    d = ImageDraw.Draw(im)
    def face(poly, top, bottom, rim):
        mask = Image.new("L", im.size)
        ImageDraw.Draw(mask).polygon(poly, fill=255)
        layer = Image.new("RGBA", im.size)
        line = ImageDraw.Draw(layer)
        for y in range(96):
            line.line((0,y,95,y), fill=tuple((a*(95-y)+b*y)//95 for a,b in zip(top,bottom))+(255,))
        im.paste(layer,(0,0),mask)
        d.line(poly+[poly[0]], fill=rim, width=4, joint="curve")
    if kind == "folder":
        face([(9,24),(14,17),(40,17),(49,27),(85,27),(86,78),(11,81)],
             (255,237,151),(188,110,27),(120,74,31))
        d.polygon([(18,34),(75,34),(75,61),(18,62)],fill=(255,251,226))
        face([(13,46),(87,41),(82,81),(9,83)], (255,246,165),(219,156,48),(139,89,35))
        d.line([(17,49),(83,45)],fill=(255,250,215),width=4)
    elif kind == "control":
        face([(10,14),(86,14),(86,72),(10,72)],(220,247,255),(60,103,159),(36,62,94))
        d.rounded_rectangle((16,20,80,65),radius=4,fill=(223,242,249),outline=(85,125,163),width=3)
        for y,x in [(29,35),(42,59),(55,43)]:
            d.line((23,y,73,y),fill=(70,111,154),width=3)
            d.rounded_rectangle((x-6,y-5,x+6,y+5),radius=3,fill=(80,145,205),outline=(27,72,123),width=2)
            d.line((x-4,y-3,x+4,y-3),fill=(242,251,255),width=2)
        face([(36,72),(60,72),(66,81),(30,81)],(227,244,252),(92,132,166),(39,68,99))
    elif kind == "network":
        face([(7,17),(72,17),(72,63),(7,63)],(224,247,255),(88,133,177),(44,73,117))
        face([(12,22),(67,22),(67,57),(12,57)],(100,211,255),(25,71,145),(40,86,142))
        face([(38,43),(91,43),(91,78),(38,78)],(220,248,255),(81,120,163),(32,64,112))
        face([(43,48),(86,48),(86,72),(43,72)],(98,217,255),(27,69,156),(57,99,154))
        d.line((55,85,77,85),fill=(196,225,247),width=5)
    elif kind == "audio":
        face([(5,37),(22,37),(44,21),(44,75),(22,59),(5,59)],(249,255,255),(110,154,193),(40,72,112))
        for r in (21,36):
            d.arc((48-r,48-r,48+r,48+r),-45,45,fill=(31,68,108),width=10)
            d.arc((48-r,48-r,48+r,48+r),-45,45,fill=(189,226,252),width=6)
    elif kind in ("notice","bluetooth","bluetooth_idle"):
        dark=(57,70,99) if kind.endswith("idle") else (28,67,134)
        pale=(145,176,205) if kind.endswith("idle") else (109,214,255)
        d.ellipse((8,7,88,89),fill=dark,outline=(26,46,80),width=3)
        d.ellipse((13,12,83,84),fill=(48,104,174),outline=(188,225,251),width=3)
        d.pieslice((17,15,79,75),195,345,fill=pale)
        if kind=="notice":
            d.ellipse((37,27,59,42),fill=(248,253,255))
            d.polygon([(36,36),(60,36),(61,53),(68,64),(28,64),(35,53)],fill=(248,253,255))
            d.ellipse((42,67,54,76),fill=(215,239,254))
        else:
            d.line([(31,36),(61,59),(48,71),(48,25),(61,37),(31,60)],fill=(245,252,255),width=5,joint="curve")
    return im.resize((size,size),LANCZOS)

for name,size,design in [
    ("icon_folder",20,"folder"),("icon_control",46,"control"),("icon_control_mini",18,"control"),
    ("tray_network",17,"network"),("tray_audio",17,"audio"),("tray_notice",16,"notice"),
    ("tray_bluetooth",16,"bluetooth"),("tray_bluetooth_idle",16,"bluetooth_idle"),
]:
    with open(f"kernel/assets/theme/{name}.qoi","wb") as out:
        out.write(encode_qoi(make_yasmin_icon(design,size)))

print("[Tema Vista] Todos os sprites Windows Vista Aero (.qoi) prontos!")
