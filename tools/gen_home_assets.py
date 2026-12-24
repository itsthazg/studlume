#!/usr/bin/env python3
"""Generate the original Home-page artwork bundled by StudLume.

Everything produced here is original project artwork released under
MIT OR Apache-2.0 (see the repository LICENSE files): three 640x400 world
thumbnails with soft rounded corners, a circular 256x256 avatar tile and
64x64 white-on-transparent icons tinted by the UI. Run from anywhere:

    python3 tools/gen_home_assets.py

Requires Pillow; outputs are deterministic and written next to the app's
other art under assets/studlume/home/.
"""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

import math

OUT = Path(__file__).resolve().parent.parent / "assets" / "studlume" / "home"
THUMB_DIR = OUT
OUT.mkdir(parents=True, exist_ok=True)


def lerp(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def alpha(c, a):
    return (c[0], c[1], c[2], round(a * 255))


def shade(c, f):
    if f <= 1.0:
        return (round(c[0] * f), round(c[1] * f), round(c[2] * f))
    return tuple(round(c[i] + (255 - c[i]) * (f - 1.0)) for i in range(3))


def vgrad(w, h, top, bottom, mid=None, mid_pos=0.5):
    img = Image.new("RGB", (w, h))
    px = img.load()
    for y in range(h):
        t = y / max(1, h - 1)
        if mid is not None and t < mid_pos:
            c = lerp(top, mid, t / mid_pos)
        elif mid is not None:
            c = lerp(mid, bottom, (t - mid_pos) / (1 - mid_pos))
        else:
            c = lerp(top, bottom, t)
        for x in range(w):
            px[x, y] = c
    return img


def composite_glow(img, center, radius, color, strength=0.8, blur=18):
    w, h = img.size
    layer = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    cx, cy = center
    d.ellipse((cx - radius, cy - radius, cx + radius, cy + radius), fill=alpha(color, strength))
    layer = layer.filter(ImageFilter.GaussianBlur(blur))
    img.paste(Image.alpha_composite(img.convert("RGBA"), layer).convert("RGB"), (0, 0))


def cloud(d, cx, cy, s, a=0.9, color=(255, 255, 255)):
    c = alpha(color, a)
    # flat rounded cloud built from pill + bumps
    parts = [
        (cx - 54 * s, cy - 8 * s, cx + 54 * s, cy + 14 * s),
        (cx - 36 * s, cy - 22 * s, cx + 2 * s, cy + 12 * s),
        (cx - 4 * s, cy - 30 * s, cx + 34 * s, cy + 12 * s),
        (cx + 16 * s, cy - 18 * s, cx + 48 * s, cy + 12 * s),
    ]
    for x0, y0, x1, y1 in parts:
        d.rounded_rectangle((x0, y0, x1, y1), radius=min(x1 - x0, y1 - y0) / 2, fill=c)
    d.rounded_rectangle((cx - 68 * s, cy + 2 * s, cx + 68 * s, cy + 18 * s), radius=8 * s, fill=c)


def sparkle(d, cx, cy, r, color=(255, 255, 255, 255), inner=0.32):
    pts = []
    for i in range(8):
        ang = -math.pi / 2 + i * math.pi / 4
        rad = r if i % 2 == 0 else r * inner
        pts.append((cx + math.cos(ang) * rad, cy + math.sin(ang) * rad))
    d.polygon(pts, fill=color)


def rotated_tile(img, cx, cy, size, angle, fill, radius=8, outline=None, ow=0):
    tile = Image.new("RGBA", (size * 3, size * 3), (0, 0, 0, 0))
    d = ImageDraw.Draw(tile)
    d.rounded_rectangle((size, size, size * 2, size * 2), radius=radius, fill=fill,
                        outline=outline, width=ow)
    tile = tile.rotate(angle, resample=Image.Resampling.BICUBIC, expand=False)
    img.alpha_composite(tile, (round(cx - size * 1.5), round(cy - size * 1.5)))


def soft_shadow(img, cx, cy, rx, ry, a=0.25, blur=8):
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    d.ellipse((cx - rx, cy - ry, cx + rx, cy + ry), fill=(15, 10, 5, round(a * 255)))
    layer = layer.filter(ImageFilter.GaussianBlur(blur))
    img.alpha_composite(layer)


def draw_cube(d, cx, by, w, h, dx=20, dy=14, color=(255, 144, 3)):
    top = shade(color, 1.22)
    left = color
    right = shade(color, 0.72)
    x0, x1 = cx - w / 2, cx + w / 2
    y0, y1 = by - h, by
    # top
    d.polygon([(x0, y0), (x0 + dx, y0 - dy), (x1 + dx, y0 - dy), (x1, y0)], fill=top)
    # front (left-facing)
    d.polygon([(x0, y0), (x1, y0), (x1, y1), (x0, y1)], fill=left)
    # right
    d.polygon([(x1, y0), (x1 + dx, y0 - dy), (x1 + dx, y1 - dy), (x1, y1)], fill=right)
    # subtle edge highlight
    d.line([(x0 + 1, y0 + 1), (x1, y0 + 1)], fill=shade(color, 1.42), width=2)


def r6_avatar(d, cx, by, h, shirt=(76, 141, 255), skin=(255, 210, 30), pants=(38, 54, 92),
              outline=(31, 25, 22), wave=True, flip=False, outline_w=3):
    """Blocky R6 avatar drawn from simple rounded rectangles, centered at cx, feet at by."""
    u = h / 5.0  # one stud (head unit)
    ow = outline_w
    # shadow-less; caller adds shadows
    leg_w, leg_h = u * 0.9, u * 1.9
    torso_w, torso_h = u * 2.0, u * 2.0
    arm_w, arm_h = u * 0.9, u * 1.9
    head = u * 1.25
    # legs
    for side in (-1, 1):
        lx = cx + side * (leg_w / 2 + u * 0.03)
        d.rounded_rectangle((lx - leg_w / 2, by - leg_h, lx + leg_w / 2, by),
                            radius=u * 0.16, fill=pants, outline=outline, width=ow)
    # torso
    ty1 = by - leg_h
    ty0 = ty1 - torso_h
    d.rounded_rectangle((cx - torso_w / 2, ty0, cx + torso_w / 2, ty1),
                        radius=u * 0.2, fill=shirt, outline=outline, width=ow)
    # arm (left down) and arm (right raised/waving)
    lx = cx - torso_w / 2 - arm_w / 2 + u * 0.05
    d.rounded_rectangle((lx - arm_w / 2, ty0 + u * 0.1, lx + arm_w / 2, ty0 + u * 0.1 + arm_h),
                        radius=u * 0.28, fill=shirt if False else skin, outline=outline, width=ow)
    rx = cx + torso_w / 2 + arm_w / 2 - u * 0.05
    if wave:
        # raised arm as a rotated rounded rect
        arm_len = arm_h + u * 0.5
        arm = Image.new("RGBA", (int(arm_w * 4), int(arm_len * 3)), (0, 0, 0, 0))
        ad = ImageDraw.Draw(arm)
        ad.rounded_rectangle((arm_w * 1.0, arm_len * 0.6, arm_w * 2.0, arm_len * 2.6),
                             radius=u * 0.3, fill=skin + (255,), outline=outline + (255,), width=ow)
        ang = 26 if flip else -28
        arm = arm.rotate(ang, resample=Image.Resampling.BICUBIC)
        # paste so the lower end meets the shoulder
        px = round(rx - arm.width / 2 + (arm_w * 0.35 if not flip else -arm_w * 0.35))
        py = round(ty0 - arm.height * 0.28)
        img_rgba = Image.new("RGBA", (1, 1))
        d._image.paste(arm, (px, py), arm) if hasattr(d, "_image") else None
        if not hasattr(d, "_image"):
            # ImageDraw created over RGBA image? fallback handled by caller passing real image
            pass
    else:
        d.rounded_rectangle((rx - arm_w / 2, ty0 + u * 0.1, rx + arm_w / 2, ty0 + u * 0.1 + arm_h),
                            radius=u * 0.28, fill=skin, outline=outline, width=ow)
    # head
    hy1 = ty0 - u * 0.05
    hy0 = hy1 - head
    d.rounded_rectangle((cx - head / 2, hy0, cx + head / 2, hy1),
                        radius=u * 0.3, fill=skin, outline=outline, width=ow)
    # face
    eye_w, eye_h = head * 0.13, head * 0.24
    ey = hy0 + head * 0.42
    for side in (-1, 1):
        ex = cx + side * head * 0.22
        d.rounded_rectangle((ex - eye_w / 2, ey - eye_h / 2, ex + eye_w / 2, ey + eye_h / 2),
                            radius=eye_w * 0.4, fill=outline)
    # smile
    my = hy0 + head * 0.62
    d.arc((cx - head * 0.24, my - head * 0.18, cx + head * 0.24, my + head * 0.16),
          start=20, end=160, fill=outline, width=max(2, round(ow * 0.9)))
    return ty0, head


# ---------------------------------------------------------------------------
# Baseplate
# ---------------------------------------------------------------------------
def gen_baseplate():
    W, H = 1280, 800
    img = vgrad(W, H, (88, 183, 255), (214, 242, 255)).convert("RGBA")
    composite_glow(img, (1080, 120), 150, (255, 246, 190), 0.85, 42)
    d = ImageDraw.Draw(img)
    # sun
    d.ellipse((1040, 80, 1120, 160), fill=(255, 244, 176, 255))
    # clouds
    cloud(d, 190, 108, 1.05, 0.88)
    cloud(d, 730, 96, 0.85, 0.78)
    cloud(d, 1180, 250, 0.95, 0.82)
    cloud(d, 420, 210, 0.6, 0.62)

    horizon = 470
    # perspective baseplate floor
    vx, vy = 640, 260
    rows = 13
    cols = 26
    ys = [horizon + (H - horizon) * ((i / rows) ** 1.55) for i in range(rows + 1)]
    xb = [-500 + j * 90 for j in range(cols + 1)]
    light = (222, 227, 235)
    dark = (183, 191, 204)
    for i in range(rows):
        y0, y1 = ys[i], ys[i + 1]
        f0 = (y0 - vy) / (H - vy)
        f1 = (y1 - vy) / (H - vy)
        for j in range(cols):
            col = light if (i + j) % 2 == 0 else dark
            x0b, x1b = xb[j], xb[j + 1]
            p0 = (vx + (x0b - vx) * f0, y0)
            p1 = (vx + (x1b - vx) * f0, y0)
            p2 = (vx + (x1b - vx) * f1, y1)
            p3 = (vx + (x0b - vx) * f1, y1)
            d.polygon([p0, p1, p2, p3], fill=col)
    # soft horizon haze
    haze = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    hd = ImageDraw.Draw(haze)
    hd.rectangle((0, horizon - 26, W, horizon + 18), fill=(240, 250, 255, 150))
    haze = haze.filter(ImageFilter.GaussianBlur(10))
    img.alpha_composite(haze)
    d = ImageDraw.Draw(img)

    # distant pastel block hills / floating builds on horizon
    pastel = [(146, 196, 255), (255, 176, 196), (168, 226, 210), (255, 214, 130)]
    for i, (x, w, h, c) in enumerate([
        (70, 74, 96, pastel[0]), (156, 48, 58, pastel[3]), (900, 60, 84, pastel[1]),
        (972, 86, 124, pastel[2]), (1084, 56, 70, pastel[0]), (1160, 44, 46, pastel[3]),
    ]):
        d.rounded_rectangle((x, horizon - h, x + w, horizon + 6), radius=10, fill=alpha(c, 0.78))
    # window dots on far builds
    for x, y in [(92, horizon - 74), (118, horizon - 74), (92, horizon - 46), (118, horizon - 46),
                 (994, horizon - 98), (1024, horizon - 98), (994, horizon - 68), (1024, horizon - 68)]:
        d.rounded_rectangle((x, y, x + 12, y + 14), radius=3, fill=(255, 255, 255, 160))

    # Block builds shadow
    soft_shadow(img, 1000, 668, 105, 26, 0.28, 12)
    soft_shadow(img, 230, 618, 110, 24, 0.25, 12)
    soft_shadow(img, 650, 640, 60, 16, 0.22, 10)
    soft_shadow(img, 575, 748, 70, 18, 0.30, 10)
    d = ImageDraw.Draw(img)

    # right build: stack of colorful blocks
    draw_cube(d, 1012, 668, 132, 112, 32, 24, (255, 92, 74))
    draw_cube(d, 986, 590, 100, 86, 26, 20, (255, 196, 30))
    draw_cube(d, 1020, 524, 72, 62, 20, 16, (46, 202, 196))
    # little antenna star
    d.line([(1014, 466), (1014, 440)], fill=(31, 25, 22), width=6)
    sparkle(d, 1014, 432, 22, (255, 226, 64, 255))

    # left build
    draw_cube(d, 222, 620, 122, 94, 30, 22, (76, 141, 255))
    draw_cube(d, 186, 552, 78, 68, 22, 16, (255, 144, 3))
    draw_cube(d, 250, 538, 60, 50, 18, 14, (255, 112, 166))

    # center small blocks
    draw_cube(d, 650, 636, 72, 58, 20, 14, (124, 92, 255))
    draw_cube(d, 692, 606, 48, 40, 14, 10, (46, 202, 196))

    # avatar standing right-front
    soft_shadow(img, 566, 742, 62, 16, 0.32, 8)
    d = ImageDraw.Draw(img)
    # draw avatar on own RGBA layer so the raised arm can rotate cleanly
    layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    ad = ImageDraw.Draw(layer)
    avatar_holder = Image.new("RGBA", (W, H), (0, 0, 0, 0))

    # Draw avatar pieces manually (wave arm)
    cx, by, h = 566, 742, 190
    u = h / 5.0
    ow = 4
    outline = (31, 25, 22, 255)
    skin = (255, 210, 30, 255)
    shirt = (66, 133, 255, 255)
    pants = (40, 58, 100, 255)
    leg_w, leg_h = u * 0.9, u * 1.9
    torso_w, torso_h = u * 2.0, u * 2.0
    arm_w, arm_h = u * 0.9, u * 1.9
    head = u * 1.25
    for side in (-1, 1):
        lx = cx + side * (leg_w / 2 + u * 0.03)
        ad.rounded_rectangle((lx - leg_w / 2, by - leg_h, lx + leg_w / 2, by),
                             radius=u * 0.16, fill=pants, outline=outline, width=ow)
    ty1 = by - leg_h
    ty0 = ty1 - torso_h
    ad.rounded_rectangle((cx - torso_w / 2, ty0, cx + torso_w / 2, ty1),
                         radius=u * 0.2, fill=shirt, outline=outline, width=ow)
    # left arm down
    lx = cx - torso_w / 2 - arm_w / 2 + 2
    ad.rounded_rectangle((lx - arm_w / 2, ty0 + 2, lx + arm_w / 2, ty0 + 2 + arm_h),
                         radius=u * 0.28, fill=skin, outline=outline, width=ow)
    # right arm raised (attached at the shoulder, waving up-right)
    shoulder = (cx + torso_w / 2 - 3, ty0 + 16)
    hand = (cx + torso_w / 2 + 46, ty0 - 48)
    aw = arm_w - 2
    for width, fill in [(aw + 2 * ow, outline), (aw, skin)]:
        ad.line([shoulder, hand], fill=fill, width=int(round(width)))
        for px_, py_ in (shoulder, hand):
            rr = width / 2
            ad.ellipse((px_ - rr, py_ - rr, px_ + rr, py_ + rr), fill=fill)
    # head
    hy1 = ty0 - 3
    hy0 = hy1 - head
    ad.rounded_rectangle((cx - head / 2, hy0, cx + head / 2, hy1),
                         radius=u * 0.3, fill=skin, outline=outline, width=ow)
    eye_w, eye_h = head * 0.13, head * 0.24
    ey = hy0 + head * 0.42
    for side in (-1, 1):
        ex = cx + side * head * 0.22
        ad.rounded_rectangle((ex - eye_w / 2, ey - eye_h / 2, ex + eye_w / 2, ey + eye_h / 2),
                             radius=eye_w * 0.4, fill=outline)
    my = hy0 + head * 0.62
    ad.arc((cx - head * 0.24, my - head * 0.18, cx + head * 0.24, my + head * 0.16),
           start=20, end=160, fill=outline, width=4)
    img.alpha_composite(layer)
    d = ImageDraw.Draw(img)

    # floating brand tiles + sparkles
    rotated_tile(img, 120, 300, 30, 18, (255, 226, 64, 255), 7, (31, 25, 22, 255), 3)
    rotated_tile(img, 340, 130, 22, -14, (255, 255, 255, 235), 6)
    rotated_tile(img, 1200, 400, 26, 22, (46, 202, 196, 255), 6, (31, 25, 22, 255), 3)
    rotated_tile(img, 760, 250, 18, 30, (255, 255, 255, 220), 5)
    d = ImageDraw.Draw(img)
    sparkle(d, 286, 252, 24, (255, 255, 255, 245))
    sparkle(d, 1140, 330, 18, (255, 240, 140, 255))
    sparkle(d, 470, 72, 16, (255, 255, 255, 240))
    sparkle(d, 880, 170, 13, (255, 255, 255, 230))
    return img.convert("RGB").resize((640, 400), Image.Resampling.LANCZOS)


# ---------------------------------------------------------------------------
# Forest
# ---------------------------------------------------------------------------
def round_tree(d, x, base_y, scale, leaf=(64, 176, 110), dark=(39, 136, 86), light=(118, 212, 144)):
    trunk_w = 20 * scale
    trunk_h = 86 * scale
    d.rounded_rectangle((x - trunk_w / 2, base_y - trunk_h, x + trunk_w / 2, base_y),
                        radius=trunk_w * 0.35, fill=(132, 88, 54), outline=(72, 46, 28), width=3)
    cy = base_y - trunk_h - 28 * scale
    blobs = [
        (-38, 16, 42), (34, 12, 44), (-8, -26, 50), (10, 28, 44), (-28, -8, 38), (28, -18, 36)
    ]
    for dx, dy, r in blobs:
        rr = r * scale
        d.ellipse((x + dx * scale - rr, cy + dy * scale - rr, x + dx * scale + rr, cy + dy * scale + rr),
                  fill=dark)
    for dx, dy, r in blobs:
        rr = r * scale * 0.88
        d.ellipse((x + dx * scale - rr - 4 * scale, cy + dy * scale - rr - 5 * scale,
                   x + dx * scale + rr - 4 * scale, cy + dy * scale + rr - 5 * scale), fill=leaf)
    for dx, dy, r in [(-24, -22, 20), (6, -38, 16), (30, -14, 13)]:
        rr = r * scale
        d.ellipse((x + dx * scale - rr - 6 * scale, cy + dy * scale - rr - 7 * scale,
                   x + dx * scale + rr - 6 * scale, cy + dy * scale + rr - 7 * scale), fill=light)


def pine_tree(d, x, base_y, scale, leaf=(52, 160, 104), dark=(29, 118, 78), light=(96, 200, 132)):
    trunk_w = 18 * scale
    trunk_h = 70 * scale
    d.rounded_rectangle((x - trunk_w / 2, base_y - trunk_h, x + trunk_w / 2, base_y),
                        radius=5 * scale, fill=(124, 82, 52), outline=(70, 44, 26), width=3)
    tiers = [(0, 150, 128), (92, 124, 112), (176, 98, 92)]  # offset up, width, height
    for up, w, h in tiers:
        yb = base_y - trunk_h - up * scale + 30 * scale
        yt = yb - h * scale
        pts_l = [(x, yt), (x - w * scale / 2, yb), (x, yb)]
        pts_r = [(x, yt), (x + w * scale / 2, yb), (x, yb)]
        d.polygon(pts_l, fill=leaf)
        d.polygon(pts_r, fill=dark)
        # outline
        d.line([(x - w * scale / 2, yb), (x, yt), (x + w * scale / 2, yb)], fill=(26, 86, 60), width=3)
        # highlight
        d.polygon([(x, yt + 12 * scale), (x - w * scale * 0.22, yb - 10 * scale), (x - w * scale * 0.05, yb - 10 * scale)],
                  fill=light)


def draw_rock(d, cx, cy, w, h, base=(154, 166, 180), dark=(112, 126, 144), light=(196, 206, 218)):
    pts = [(cx - w * 0.48, cy), (cx - w * 0.36, cy - h * 0.62), (cx - w * 0.08, cy - h),
           (cx + w * 0.24, cy - h * 0.86), (cx + w * 0.46, cy - h * 0.38), (cx + w * 0.42, cy)]
    d.polygon(pts, fill=base)
    d.polygon([(cx + w * 0.02, cy - h * 0.86), (cx + w * 0.46, cy - h * 0.38), (cx + w * 0.42, cy), (cx + w * 0.05, cy)],
              fill=dark)
    d.polygon([(cx - w * 0.32, cy - h * 0.56), (cx - w * 0.08, cy - h * 0.92), (cx + w * 0.04, cy - h * 0.8),
               (cx - w * 0.16, cy - h * 0.45)], fill=light)


def gen_forest():
    W, H = 1280, 800
    img = vgrad(W, H, (98, 205, 255), (236, 252, 255), mid=(190, 240, 255), mid_pos=0.55).convert("RGBA")
    composite_glow(img, (1060, 120), 160, (255, 246, 190), 0.9, 46)
    d = ImageDraw.Draw(img)
    d.ellipse((1010, 74, 1110, 174), fill=(255, 245, 180, 255))
    cloud(d, 240, 120, 1.05, 0.9)
    cloud(d, 620, 86, 0.78, 0.78)
    cloud(d, 880, 196, 0.9, 0.82)
    cloud(d, 120, 236, 0.6, 0.55)

    # distant mountains / hills
    d.ellipse((-220, 350, 520, 760), fill=(178, 231, 210))
    d.ellipse((360, 380, 1040, 800), fill=(160, 224, 198))
    d.ellipse((840, 330, 1520, 760), fill=(184, 234, 214))
    # mid hills
    d.ellipse((-200, 470, 640, 860), fill=(116, 205, 146))
    d.ellipse((520, 470, 1420, 880), fill=(104, 197, 138))
    # front ground
    d.ellipse((-300, 560, 900, 1040), fill=(78, 178, 112))
    d.ellipse((520, 560, 1700, 1060), fill=(66, 166, 102))
    ground = Image.new("RGB", (W, H))
    gpx = ground.load()
    for y in range(H):
        t = max(0.0, (y - 610) / (H - 610))
        c = lerp((84, 186, 118), (41, 132, 84), t)
        for x in range(W):
            gpx[x, y] = c
    mask = Image.new("L", (W, H), 0)
    md = ImageDraw.Draw(mask)
    md.ellipse((-320, 610, 960, 1120), fill=255)
    md.ellipse((480, 610, 1760, 1140), fill=255)
    img.paste(ground.convert("RGBA"), (0, 0), mask)
    d = ImageDraw.Draw(img)

    # winding path
    path = [(520, 820), (620, 720), (640, 660), (610, 620), (650, 590), (760, 566), (860, 552),
            (880, 540), (760, 552), (630, 578), (566, 612), (596, 664), (560, 724), (440, 820)]
    d.polygon(path, fill=(244, 221, 168, 255))
    d.line(path[:8], fill=(220, 190, 132), width=4)

    # background pines on hills
    pine_tree(d, 420, 580, 0.62, leaf=(72, 170, 116), dark=(44, 138, 94), light=(120, 204, 148))
    pine_tree(d, 470, 566, 0.5, leaf=(82, 178, 122), dark=(52, 146, 100), light=(128, 210, 154))
    pine_tree(d, 874, 572, 0.62, leaf=(66, 164, 110), dark=(40, 130, 88), light=(116, 200, 144))
    pine_tree(d, 944, 588, 0.72, leaf=(56, 156, 102), dark=(34, 122, 82), light=(108, 194, 136))
    pine_tree(d, 1010, 600, 0.55, leaf=(74, 172, 118), dark=(46, 138, 94), light=(122, 206, 150))

    # mid trees and props cast shadows
    soft_shadow(img, 232, 704, 120, 24, 0.28, 10)
    soft_shadow(img, 1088, 708, 130, 26, 0.28, 10)
    soft_shadow(img, 190, 682, 46, 10, 0.25, 6)
    d = ImageDraw.Draw(img)

    # left round trees
    round_tree(d, 150, 676, 1.05)
    round_tree(d, 282, 642, 0.84)
    # right round trees
    round_tree(d, 1118, 688, 1.15)
    round_tree(d, 1016, 648, 0.86)

    # wooden bench (left-center) and barrel (right-center)
    # bench
    bx, by = 196, 684
    d.rounded_rectangle((bx - 52, by - 44, bx + 52, by - 28), radius=7, fill=(176, 122, 72), outline=(92, 60, 34), width=4)
    d.rounded_rectangle((bx - 52, by - 20, bx + 52, by - 8), radius=5, fill=(192, 136, 82), outline=(92, 60, 34), width=4)
    for lx in (bx - 42, bx + 42):
        d.rounded_rectangle((lx - 6, by - 12, lx + 6, by + 14), radius=4, fill=(104, 68, 38), outline=(66, 42, 22), width=3)
    # barrel
    brx, bry = 1066, 690
    d.rounded_rectangle((brx - 26, bry - 52, brx + 26, bry), radius=12, fill=(164, 110, 62), outline=(84, 54, 30), width=4)
    d.rounded_rectangle((brx - 27, bry - 40, brx + 27, bry - 30), radius=4, fill=(110, 114, 124), outline=(60, 64, 74), width=3)
    d.rounded_rectangle((brx - 27, bry - 18, brx + 27, bry - 8), radius=4, fill=(110, 114, 124), outline=(60, 64, 74), width=3)

    # rocks foreground
    soft_shadow(img, 360, 756, 84, 16, 0.28, 8)
    d = ImageDraw.Draw(img)
    draw_rock(d, 360, 756, 150, 86)
    draw_rock(d, 446, 766, 80, 46, base=(146, 158, 172), dark=(106, 120, 138), light=(188, 198, 210))
    draw_rock(d, 880, 746, 112, 64)

    # foreground foliage corners
    for cx, cy, r, col in [(20, 800, 130, (34, 118, 76)), (120, 806, 90, (48, 140, 94)),
                            (1260, 800, 140, (34, 118, 76)), (1160, 812, 86, (48, 140, 94))]:
        d.ellipse((cx - r, cy - r, cx + r, cy + r), fill=col)

    # flowers dots
    for x, y, c in [(310, 732, (255, 226, 64)), (532, 700, (255, 255, 255)), (760, 724, (255, 144, 3)),
                    (962, 706, (255, 226, 64)), (700, 764, (255, 255, 255)), (240, 770, (255, 144, 3))]:
        d.ellipse((x - 5, y - 5, x + 5, y + 5), fill=c)
        d.ellipse((x - 2, y - 2, x + 2, y + 2), fill=(255, 160, 60))

    # sparkles / floating leaves
    rotated_tile(img, 420, 260, 16, 25, (255, 226, 64, 235), 4)
    rotated_tile(img, 742, 320, 13, -20, (255, 255, 255, 220), 4)
    d = ImageDraw.Draw(img)
    sparkle(d, 690, 180, 18, (255, 255, 255, 240))
    sparkle(d, 326, 196, 13, (255, 246, 170, 240))
    sparkle(d, 1160, 306, 15, (255, 255, 255, 235))
    return img.convert("RGB").resize((640, 400), Image.Resampling.LANCZOS)


# ---------------------------------------------------------------------------
# Obby
# ---------------------------------------------------------------------------
def slab(d, cx, cy, w, color, thick=18, dx=16, rise=12):
    x0, x1 = cx - w / 2, cx + w / 2
    top = shade(color, 1.16)
    side = shade(color, 0.74)
    front = shade(color, 0.92)
    # front thickness
    d.polygon([(x0, cy), (x1, cy), (x1, cy + thick), (x0, cy + thick)], fill=front)
    # right side
    d.polygon([(x1, cy), (x1 + dx, cy - rise), (x1 + dx, cy - rise + thick), (x1, cy + thick)], fill=side)
    # top
    d.polygon([(x0, cy), (x1, cy), (x1 + dx, cy - rise), (x0 + dx, cy - rise)], fill=top)
    # top highlight edge
    d.line([(x0 + dx + 3, cy - rise + 1), (x1 + dx - 3, cy - rise + 1)], fill=shade(color, 1.45), width=3)
    d.line([(x0, cy), (x0 + dx, cy - rise)], fill=shade(color, 0.86), width=2)
    # little stud circles on top (2x2)
    for fx in (0.3, 0.7):
        sx = x0 + w * fx + dx * 0.5
        sy = cy - rise * 0.5 + 2
        d.ellipse((sx - 5, sy - 3, sx + 5, sy + 3), fill=shade(color, 1.34), outline=shade(color, 0.82))


def dotted_arc(d, p0, p1, lift=70, n=9, r=5, color=(255, 255, 255, 220)):
    x0, y0 = p0
    x1, y1 = p1
    mx, my = (x0 + x1) / 2, (y0 + y1) / 2 - lift
    for i in range(1, n):
        t = i / n
        x = (1 - t) ** 2 * x0 + 2 * (1 - t) * t * mx + t ** 2 * x1
        y = (1 - t) ** 2 * y0 + 2 * (1 - t) * t * my + t ** 2 * y1
        d.ellipse((x - r, y - r, x + r, y + r), fill=color)


def gen_obby():
    W, H = 1280, 800
    img = vgrad(W, H, (74, 189, 255), (255, 233, 196), mid=(173, 232, 255), mid_pos=0.55).convert("RGBA")
    composite_glow(img, (200, 140), 170, (255, 240, 170), 0.85, 50)
    d = ImageDraw.Draw(img)
    d.ellipse((140, 76, 260, 196), fill=(255, 244, 176, 255))
    cloud(d, 420, 120, 1.0, 0.9)
    cloud(d, 980, 180, 1.15, 0.86)
    cloud(d, 660, 70, 0.75, 0.75)
    cloud(d, 140, 480, 0.95, 0.72)
    cloud(d, 1080, 620, 1.05, 0.8)
    cloud(d, 520, 734, 0.85, 0.65)
    cloud(d, 860, 470, 0.6, 0.55)

    # faint floating background platforms
    for cx, cy, w, c in [(560, 380, 54, (255, 255, 255)), (760, 110, 44, (255, 255, 255)),
                         (240, 650, 40, (255, 255, 255)), (1120, 350, 48, (255, 255, 255))]:
        lay = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        ld = ImageDraw.Draw(lay)
        slab(ld, cx, cy, w, c, thick=12, dx=10, rise=8)
        r, g, b, a = lay.split()
        lay = Image.merge("RGBA", (r, g, b, a.point(lambda v: int(v * 0.28))))
        img.alpha_composite(lay)
    d = ImageDraw.Draw(img)

    # dotted jump arcs between platforms (behind pads)
    pads = [
        (176, 690, 172, (46, 202, 196)),
        (392, 562, 146, (255, 208, 60)),
        (622, 452, 150, (255, 112, 166)),
        (848, 346, 156, (255, 144, 3)),
        (1046, 244, 178, (126, 104, 255)),
    ]
    for (x0, y0, w0, _), (x1, y1, w1, _) in zip(pads, pads[1:]):
        dotted_arc(d, (x0 + w0 * 0.22, y0 - 2), (x1 - w1 * 0.2, y1 - 2), lift=74, n=8, r=5)

    # pad shadows (soft, below)
    for cx, cy, w, _ in pads:
        soft_shadow(img, cx + 6, cy + 34, w * 0.42, 10, 0.22, 8)
    d = ImageDraw.Draw(img)
    # draw slabs from back to front
    for cx, cy, w, c in reversed(pads):
        slab(d, cx, cy, w, c, thick=20, dx=18, rise=14)

    # checkpoint flag on second pad
    fx, fy = 438, 562
    d.rounded_rectangle((fx - 3, fy - 86, fx + 3, fy - 2), radius=2, fill=(250, 250, 250), outline=(31, 25, 22), width=2)
    d.polygon([(fx + 3, fy - 84), (fx + 46, fy - 70), (fx + 3, fy - 54)], fill=(46, 200, 118))
    d.line([(fx + 3, fy - 84), (fx + 46, fy - 70), (fx + 3, fy - 54)], fill=(31, 25, 22), width=2)

    # finish portal / goal on top pad
    gx, gy = 1084, 244
    composite_glow(img, (gx, gy - 46), 60, (255, 238, 140), 0.85, 20)
    d = ImageDraw.Draw(img)
    d.ellipse((gx - 26, gy - 88, gx + 26, gy - 36), fill=(255, 230, 76, 255), outline=(31, 25, 22), width=4)
    sparkle(d, gx, gy - 62, 20, (255, 255, 255, 255))
    d.line([(gx, gy - 2), (gx, gy - 36)], fill=(31, 25, 22), width=5)

    # small avatar leaping from pad 2 to pad 3
    lx, ly = 512, 458
    layer = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    ad = ImageDraw.Draw(layer)
    cx, cy = lx, ly
    u = 17.0
    ow = 4
    outline = (31, 25, 22, 255)
    skin = (255, 210, 30, 255)
    shirt = (66, 133, 255, 255)
    pants = (40, 58, 100, 255)
    # legs spread
    for side, ang in [(-1, -24), (1, 24)]:
        leg = Image.new("RGBA", (120, 140), (0, 0, 0, 0))
        ld = ImageDraw.Draw(leg)
        ld.rounded_rectangle((45, 12, 45 + u * 0.82, 12 + u * 1.8), radius=u * 0.2, fill=pants, outline=outline, width=ow)
        leg = leg.rotate(ang, resample=Image.Resampling.BICUBIC)
        layer.alpha_composite(leg, (round(cx + side * u * 0.5 - 60), round(cy - 8)))
    # torso
    ad.rounded_rectangle((cx - u, cy - u * 1.9, cx + u, cy + u * 0.25), radius=u * 0.22,
                         fill=shirt, outline=outline, width=ow)
    # arms up
    for side, ang in [(-1, 128), (1, -128)]:
        arm = Image.new("RGBA", (120, 140), (0, 0, 0, 0))
        ad2 = ImageDraw.Draw(arm)
        ad2.rounded_rectangle((45, 14, 45 + u * 0.82, 14 + u * 1.8), radius=u * 0.3, fill=skin, outline=outline, width=ow)
        arm = arm.rotate(ang, resample=Image.Resampling.BICUBIC, center=(45 + u * 0.41, 14 + u * 0.9))
        layer.alpha_composite(arm, (round(cx + side * u * 1.05 - 60), round(cy - u * 2.0 - 36)))
    # head
    ad.rounded_rectangle((cx - u * 0.66, cy - u * 3.1, cx + u * 0.66, cy - u * 1.8), radius=u * 0.3,
                         fill=skin, outline=outline, width=ow)
    ey = cy - u * 2.58
    for side in (-1, 1):
        ad.ellipse((cx + side * u * 0.28 - 3, ey - 3, cx + side * u * 0.28 + 3, ey + 4), fill=outline)
    ad.arc((cx - u * 0.3, cy - u * 2.44, cx + u * 0.3, cy - u * 2.12), start=20, end=160, fill=outline, width=3)
    img.alpha_composite(layer)
    d = ImageDraw.Draw(img)

    # floating sparkles / brand tiles
    rotated_tile(img, 300, 260, 22, 18, (255, 226, 64, 240), 6, (31, 25, 22, 235), 3)
    rotated_tile(img, 760, 640, 26, -16, (255, 255, 255, 230), 6)
    rotated_tile(img, 1120, 500, 20, 24, (46, 202, 196, 240), 5, (31, 25, 22, 235), 3)
    d = ImageDraw.Draw(img)
    sparkle(d, 356, 420, 20, (255, 255, 255, 245))
    sparkle(d, 760, 250, 24, (255, 255, 255, 245))
    sparkle(d, 1210, 204, 18, (255, 246, 160, 250))
    sparkle(d, 590, 620, 15, (255, 255, 255, 235))
    sparkle(d, 910, 590, 13, (255, 255, 255, 220))
    return img.convert("RGB").resize((640, 400), Image.Resampling.LANCZOS)


# ---------------------------------------------------------------------------
# Avatar tile (256x256 opaque, clipped in UI)
# ---------------------------------------------------------------------------
def gen_avatar():
    S = 256
    img = vgrad(S, S, (255, 228, 84), (255, 178, 0)).convert("RGBA")
    # soft diagonal sheen
    sheen = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    sd = ImageDraw.Draw(sheen)
    sd.polygon([(0, 0), (S * 0.72, 0), (0, S * 0.72)], fill=(255, 255, 255, 46))
    sd.polygon([(S, S * 0.25), (S, S), (S * 0.25, S)], fill=(196, 104, 0, 40))
    img.alpha_composite(sheen)
    d = ImageDraw.Draw(img)
    outline = (31, 25, 22, 255)
    # torso (blue) shoulders
    d.rounded_rectangle((48, 170, 208, 280), radius=28, fill=(66, 133, 255, 255), outline=outline, width=8)
    # collar / stripe
    d.rounded_rectangle((108, 176, 148, 204), radius=8, fill=(255, 255, 255, 235))
    # head
    d.rounded_rectangle((76, 42, 180, 176), radius=26, fill=(255, 250, 238, 255), outline=outline, width=8)
    # eyes
    d.rounded_rectangle((102, 94, 116, 124), radius=6, fill=outline)
    d.rounded_rectangle((140, 94, 154, 124), radius=6, fill=outline)
    # smile
    d.arc((104, 112, 152, 158), start=22, end=158, fill=outline, width=7)
    # tiny sparkle
    sparkle(d, 216, 48, 18, (255, 255, 255, 245))
    return img.convert("RGB")


# ---------------------------------------------------------------------------
# Monochrome white icons (tinted in UI), 64x64 RGBA
# ---------------------------------------------------------------------------
def icon_base():
    return Image.new("RGBA", (256, 256), (0, 0, 0, 0))


def finish_icon(img):
    return img.resize((64, 64), Image.Resampling.LANCZOS)


def icon_home():
    img = icon_base(); d = ImageDraw.Draw(img)
    d.polygon([(128, 26), (240, 122), (212, 122), (212, 224), (148, 224), (148, 162),
               (108, 162), (108, 224), (44, 224), (44, 122), (16, 122)], fill=(255, 255, 255, 255))
    d.rounded_rectangle((44, 122, 212, 224), radius=18, fill=(255, 255, 255, 255))
    d.rounded_rectangle((44, 60, 212, 140), radius=18, fill=(0, 0, 0, 0))
    # redo clean silhouette: roof + rounded body with door cutout
    img = icon_base(); d = ImageDraw.Draw(img)
    d.rounded_rectangle((48, 112, 208, 226), radius=20, fill=(255, 255, 255, 255))
    d.polygon([(128, 28), (236, 118), (20, 118)], fill=(255, 255, 255, 255))
    d.rounded_rectangle((104, 154, 152, 226), radius=12, fill=(0, 0, 0, 0))
    return finish_icon(img)


def icon_compass():
    img = icon_base(); d = ImageDraw.Draw(img)
    d.ellipse((22, 22, 234, 234), fill=(255, 255, 255, 255))
    d.ellipse((54, 54, 202, 202), fill=(0, 0, 0, 0))
    # 4-point compass needle
    d.polygon([(128, 32), (152, 128), (128, 224), (104, 128)], fill=(255, 255, 255, 255))
    d.polygon([(32, 128), (128, 104), (224, 128), (128, 152)], fill=(255, 255, 255, 255))
    d.ellipse((114, 114, 142, 142), fill=(0, 0, 0, 0))
    return finish_icon(img)


def icon_profile():
    img = icon_base(); d = ImageDraw.Draw(img)
    d.ellipse((82, 26, 174, 118), fill=(255, 255, 255, 255))
    d.rounded_rectangle((34, 132, 222, 280), radius=86, fill=(255, 255, 255, 255))
    return finish_icon(img)


def icon_play():
    img = icon_base(); d = ImageDraw.Draw(img)
    d.polygon([(78, 42), (220, 128), (78, 214)], fill=(255, 255, 255, 255))
    for cx, cy in [(80, 46), (78, 210), (214, 128)]:
        pass
    return finish_icon(img)


def icon_check():
    img = icon_base(); d = ImageDraw.Draw(img)
    pts = [(48, 136), (104, 192), (208, 70)]
    d.line(pts, fill=(255, 255, 255, 255), width=36, joint="curve")
    for x, y in pts:
        d.ellipse((x - 18, y - 18, x + 18, y + 18), fill=(255, 255, 255, 255))
    return finish_icon(img)


def icon_star():
    img = icon_base(); d = ImageDraw.Draw(img)
    pts = []
    for i in range(10):
        ang = -math.pi / 2 + i * math.pi / 5
        r = 110 if i % 2 == 0 else 50
        pts.append((128 + math.cos(ang) * r, 128 + math.sin(ang) * r))
    d.polygon(pts, fill=(255, 255, 255, 255))
    return finish_icon(img)


def icon_search():
    img = icon_base(); d = ImageDraw.Draw(img)
    white = (255, 255, 255, 255)
    # magnifier ring (outer circle minus transparent inner circle)
    d.ellipse((28, 28, 172, 172), fill=white)
    d.ellipse((60, 60, 140, 140), fill=(0, 0, 0, 0))
    # rounded handle from the ring's lower-right edge
    d.line([(158, 158), (222, 222)], fill=white, width=34)
    d.ellipse((141, 141, 175, 175), fill=white)
    d.ellipse((205, 205, 239, 239), fill=white)
    return finish_icon(img)


def _supersampled_mask(size, draw_mask):
    """Draw an anti-aliased 8-bit mask at 4x and box/Lanczos downsample."""
    w, h = size
    scale = 4
    mask = Image.new("L", (w * scale, h * scale), 0)
    draw_mask(ImageDraw.Draw(mask), scale)
    return mask.resize((w, h), Image.Resampling.LANCZOS)


def rounded_thumbnail(img_rgb, radius=40):
    """Bake the rounded-corner alpha into a 640x400 world thumbnail.

    Bevy's UI ImageNode clips as a rectangle, so the rounding is part of the
    PNG: cards, the featured hero poster and the Discover grid can display it
    at any width without a rounded-clip shader.
    """
    img = img_rgb.convert("RGBA")
    w, h = img.size

    def mask(draw, s):
        draw.rounded_rectangle((0, 0, w * s - 1, h * s - 1), radius=radius * s, fill=255)

    img.putalpha(_supersampled_mask((w, h), mask))
    return img


def circular_avatar(img_rgb):
    img = img_rgb.convert("RGBA")
    w, h = img.size
    img.putalpha(_supersampled_mask((w, h), lambda draw, s: draw.ellipse((0, 0, w * s - 1, h * s - 1), fill=255)))
    return img


if __name__ == "__main__":
    thumbs = [
        ("world_baseplate.png", gen_baseplate()),
        ("world_forest.png", gen_forest()),
        ("world_obby.png", gen_obby()),
    ]
    for filename, rgb in thumbs:
        rounded_thumbnail(rgb).save(THUMB_DIR / filename, format="PNG", optimize=True)
    circular_avatar(gen_avatar()).save(OUT / "avatar.png", format="PNG", optimize=True)
    for name, fn in [("icon_home", icon_home), ("icon_compass", icon_compass),
                     ("icon_profile", icon_profile), ("icon_play", icon_play),
                     ("icon_check", icon_check), ("icon_star", icon_star),
                     ("icon_search", icon_search)]:
        fn().save(OUT / (name + ".png"), format="PNG", optimize=True)
    for path in sorted(OUT.glob("*.png")):
        im = Image.open(path)
        print(path.name, im.size, im.mode, path.stat().st_size)
