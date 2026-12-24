"""Builds the OCR and Auto-Read test set used to compare both versions of the app.

Every image is synthetic (original lines, Windows fonts, generated backgrounds) and the seed is fixed, so
running it twice gives the same files. Output goes to bench/data, which is not committed.
"""
import json, math, random, shutil
from pathlib import Path
import cv2, numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

OUT = Path(__file__).parent / "data"
FONTS = Path("C:/Windows/Fonts")
LINES = [
    "I thought the gate would hold until morning.",
    "Kaelith... you came back. After all this time, you actually came back.",
    "Don't touch the lantern! It's the only thing keeping them away.",
    "The road to Eldenmere is closed. Take the river path, and don't stop for anyone.",
    "\"Stay behind me,\" she said. \"Whatever happens, do not look at its eyes.\"",
    "We lost forty-two people in the first attack. Forty-two! And you want to go back?",
    "If Valdris falls, the whole valley burns. Is that what you want?",
    "Hmm. You're not from around here, are you?",
    "Bring me 3 moonpetals and 12 iron nails, and I'll see what I can do.",
    "My grandfather built this ship. I'll be damned if I let you sink it.",
    "The Sunspire was never a tower. It was a warning.",
    "Quiet. Something's moving behind the wall.",
    "I can't promise you'll be safe, but I can promise you won't be alone.",
    "They call it Wyrmblood fever. No one has ever recovered from it.",
    "What do you mean, \"he left\"? Left where? When?",
    "Listen carefully: once the bell rings, you'll have about ninety seconds.",
    "You always were a terrible liar, Orin.",
    "The captain wants everyone on deck - now, not in five minutes.",
    "I remember the smell of rain, the sound of bells, and nothing else.",
    "Fine. Keep your secrets. Just don't expect me to bury you when they catch up.",
    "Nobody leaves the Hollow without paying. That's the rule, friend.",
    "It isn't magic. It's just a very old machine that nobody understands anymore.",
    "Run, Mirelle! Run and don't look back!",
    "So this is how it ends... with a key, a door, and no idea what's behind it.",
]
NAMES = ["Kaelith", "Orin", "Mirelle", "Captain Voss", "Old Tam", "Sister Ilse"]


def font(name, size):
    return ImageFont.truetype(str(FONTS / name), size)


def wrap(text, f, width):
    lines, current = [], ""
    for word in text.split(" "):
        trial = (current + " " + word).strip()
        if f.getlength(trial) > width and current:
            lines.append(current); current = word
        else:
            current = trial
    return lines + [current]


def scene(w, h, rng, bright=0.45, detail=1.0):
    """A blurred, noisy picture that behaves like game scenery behind a subtitle."""
    small = Image.new("RGB", (w // 2 + 1, h // 2 + 1))
    d = ImageDraw.Draw(small)
    base = [rng.randint(20, 120) for _ in range(3)]
    for y in range(small.height):
        k = y / small.height
        d.line([(0, y), (small.width, y)], fill=tuple(int(c * (0.6 + 0.8 * k)) for c in base))
    for _ in range(int(26 * detail)):
        x, y, s = rng.randint(-40, small.width), rng.randint(-40, small.height), rng.randint(8, 90)
        c = tuple(rng.randint(10, 210) for _ in range(3))
        (d.ellipse if rng.random() < .5 else d.rectangle)([x, y, x + s, y + rng.randint(8, 70)], fill=c)
    img = small.filter(ImageFilter.GaussianBlur(3)).resize((w, h), Image.BICUBIC)
    a = np.asarray(img).astype(np.float32)
    a = a / max(1, a.mean()) * 255 * bright
    noise = np.random.default_rng(rng.randint(0, 1 << 30)).normal(0, 7 * detail, a.shape)
    return Image.fromarray(np.clip(a + noise, 0, 255).astype(np.uint8))


def draw(img, lines, f, fill, xy, spacing, stroke=0, stroke_fill=None, shadow=None):
    d = ImageDraw.Draw(img); x, y = xy
    for line in lines:
        if shadow: d.text((x + shadow, y + shadow), line, font=f, fill=(0, 0, 0))
        d.text((x, y), line, font=f, fill=fill, stroke_width=stroke, stroke_fill=stroke_fill)
        y += spacing
    return img


def box(img, rect, color, alpha):
    over = Image.new("RGB", img.size, color); mask = Image.new("L", img.size, 0)
    ImageDraw.Draw(mask).rounded_rectangle(rect, 10, fill=int(255 * alpha))
    return Image.composite(over, img, mask)


# name -> (font files, pixel sizes, render)
def make(category, text, rng, size=(917, 155)):
    w, h = size
    def fit(files, px, pad=26, leading=1.32):
        f = font(rng.choice(files), px); lines = wrap(text, f, w - 2 * pad); step = int(px * leading)
        return f, lines, (pad, max(6, (h - step * len(lines)) // 2)), step
    if category == "clean":
        f, l, xy, s = fit(["segoeui.ttf", "calibri.ttf", "verdana.ttf"], 28); return draw(Image.new("RGB", size, (16, 18, 26)), l, f, (240, 240, 240), xy, s), l
    if category == "small":
        f, l, xy, s = fit(["segoeui.ttf", "tahoma.ttf", "calibri.ttf"], rng.choice([14, 15, 16])); return draw(box(scene(w, h, rng), (4, 4, w - 4, h - 4), (8, 10, 16), .82), l, f, (228, 228, 228), xy, s), l
    if category == "tiny":
        f, l, xy, s = fit(["segoeui.ttf", "tahoma.ttf"], rng.choice([11, 12])); return draw(Image.new("RGB", size, (22, 24, 30)), l, f, (215, 215, 215), xy, s), l
    if category == "serif":
        f, l, xy, s = fit(["pala.ttf", "georgiai.ttf", "constan.ttf", "gara.ttf"], 27); return draw(box(scene(w, h, rng, .3), (0, 0, w, h), (52, 38, 24), .75), l, f, (236, 220, 184), xy, s), l
    if category == "outlined":
        f, l, xy, s = fit(["trebucbd.ttf", "arialbd.ttf", "verdanab.ttf"], 26); return draw(scene(w, h, rng, .5, 1.3), l, f, (255, 255, 255), xy, s, 2, (0, 0, 0)), l
    if category == "faint":
        f, l, xy, s = fit(["segoeui.ttf", "calibri.ttf", "corbel.ttf"], 24); g = rng.randint(62, 80); return draw(Image.new("RGB", size, (24, 26, 32)), l, f, (g, g, g + 4), xy, s), l
    if category == "low_contrast":
        f, l, xy, s = fit(["arial.ttf", "segoeui.ttf"], 27); return draw(scene(w, h, rng, .72, .5), l, f, (252, 252, 252), xy, s, shadow=1), l
    if category == "busy":
        f, l, xy, s = fit(["arial.ttf", "segoeuib.ttf", "trebuc.ttf"], 27); return draw(scene(w, h, rng, .42, 1.8), l, f, (250, 250, 250), xy, s, shadow=2), l
    if category == "glass":
        f, l, xy, s = fit(["segoeui.ttf", "candara.ttf", "corbel.ttf"], 24); return draw(box(scene(w, h, rng, .5, 1.4), (6, 6, w - 6, h - 6), (10, 14, 24), .5), l, f, (245, 245, 245), xy, s), l
    if category == "stylized":
        f, l, xy, s = fit(["papyrus.ttf", "AGENCYR.TTF", "GOTHIC.TTF", "ROCK.TTF", "framd.ttf", "comic.ttf", "bahnschrift.ttf"], 28); return draw(box(scene(w, h, rng, .35), (0, 0, w, h), (18, 12, 34), .72), l, f, (244, 238, 255), xy, s), l
    if category == "parchment":
        f, l, xy, s = fit(["palai.ttf", "constani.ttf", "timesi.ttf"], 27); return draw(box(scene(w, h, rng, .75, .6), (0, 0, w, h), (214, 196, 158), .85), l, f, (62, 40, 22), xy, s), l
    if category == "colored":
        f, l, xy, s = fit(["segoeuib.ttf", "trebucbd.ttf"], 25); return draw(box(scene(w, h, rng, .4), (0, 0, w, h), (12, 16, 30), .7), l, f, rng.choice([(255, 214, 74), (120, 220, 255), (255, 150, 120)]), xy, s), l
    if category == "soft":  # upscaled dynamic-resolution text
        f, l, xy, s = fit(["segoeui.ttf", "arial.ttf"], 25); im = draw(box(scene(w, h, rng, .4), (0, 0, w, h), (14, 16, 22), .7), l, f, (240, 240, 240), xy, s); return im.resize((int(w * .62), int(h * .62)), Image.BILINEAR).resize(size, Image.BILINEAR), l
    if category == "pixel":  # retro font: small render, hard upscale
        f = font("tahoma.ttf", 11); lines = wrap(text, f, w // 3 - 12); im = Image.new("1", (w // 3, h // 3)); d = ImageDraw.Draw(im); y = 3
        for line in lines: d.text((6, y), line, font=f, fill=1); y += 14
        a = np.asarray(im.convert("L")); rgb = np.zeros((*a.shape, 3), np.uint8) + np.array([20, 24, 60], np.uint8); rgb[a > 0] = (248, 248, 248)
        return Image.fromarray(cv2.resize(rgb, (w, h), interpolation=cv2.INTER_NEAREST)), lines
    if category == "named":  # speaker name above the line
        name = rng.choice(NAMES); nf = font("segoeuib.ttf", 24); f = font("segoeui.ttf", 25); lines = wrap(text, f, w - 60); im = box(scene(w, h, rng, .4), (0, 0, w, h), (10, 12, 20), .74); draw(im, [name], nf, (255, 206, 92), (26, 10), 30); draw(im, lines, f, (242, 242, 242), (26, 52), 34); return im, [name] + lines
    if category == "large":  # the same dialogue on a 4K screen
        w, h = 1840, 320
        f = font(rng.choice(["segoeui.ttf", "trebuc.ttf", "pala.ttf"]), 58); lines = wrap(text, f, w - 100)
        return draw(box(scene(w, h, rng, .4), (0, 0, w, h), (12, 14, 24), .7), lines, f, (240, 240, 240), (50, (h - 76 * len(lines)) // 2), 76), lines
    if category == "yellow":  # film-style subtitles
        f, l, xy, s = fit(["arialbd.ttf", "trebucbd.ttf"], 27); return draw(scene(w, h, rng, .5, 1.5), l, f, (255, 226, 60), xy, s, 2, (0, 0, 0)), l
    if category == "paragraph":  # item descriptions and letters
        w, h = 760, 230; f = font(rng.choice(["segoeui.ttf", "georgia.ttf", "calibri.ttf"]), 19); lines = wrap(text + " " + LINES[rng.randrange(len(LINES))] + " " + LINES[rng.randrange(len(LINES))], f, w - 50)
        return draw(box(scene(w, h, rng, .4), (0, 0, w, h), (16, 18, 28), .78), lines, f, (226, 226, 230), (25, 22), 27), lines
    raise ValueError(category)


CATEGORIES = ["clean", "small", "tiny", "serif", "outlined", "faint", "low_contrast", "busy", "glass", "stylized", "parchment", "colored", "soft", "pixel", "named", "large", "yellow", "paragraph"]


def ocr_set(per=8):
    folder = OUT / "ocr"; folder.mkdir(parents=True); items = []
    for ci, category in enumerate(CATEGORIES):
        for i in range(per):
            rng = random.Random(1000 * ci + i); text = LINES[(ci * 5 + i * 3) % len(LINES)]
            image, lines = make(category, text, rng); name = f"{category}_{i}.png"; image.save(folder / name)
            items.append({"file": name, "category": category, "text": "\n".join(lines)})
    (folder / "manifest.json").write_text(json.dumps(items, indent=1), encoding="utf-8"); return len(items)


def auto_scenarios():
    """Timelines of frames; each says which complete lines should be spoken, in order."""
    folder = OUT / "auto"; folder.mkdir(parents=True); f = font("segoeui.ttf", 26); W, H = 917, 155; total = 0
    def frame(rng, text, moving=None):
        bg = moving if moving is not None else Image.new("RGB", (W, H), (14, 16, 24)); bg = box(bg, (0, 0, W, H), (10, 12, 20), .78) if moving is not None else bg
        return draw(bg.copy(), wrap(text, f, W - 52), f, (240, 240, 240), (26, 26), 36) if text else bg
    def scenario(name, steps, expected, end):
        nonlocal total; d = folder / name; d.mkdir(); out = []
        for i, (t, image) in enumerate(steps): image.save(d / f"{i:04}.png"); out.append({"t": t, "file": f"{i:04}.png"}); total += 1
        (d / "timeline.json").write_text(json.dumps({"frames": out, "expected": expected, "end": end}), encoding="utf-8")
    def typed(start, text, cps=45, step=40):
        out, n = [], 0
        while n < len(text): out.append((start + int(n * 1000 / cps), text[:n + 1])); n += max(1, round(cps * step / 1000))
        return out + [(start + int(len(text) * 1000 / cps), text)]
    a, b, c, e = LINES[1], LINES[2], LINES[6], LINES[12]; r = random.Random(7)
    scenario("static", [(0, frame(r, "")), (600, frame(r, a)), (4600, frame(r, b)), (8600, frame(r, c))], [{"t": 600, "text": a}, {"t": 4600, "text": b}, {"t": 8600, "text": c}], 12000)
    steps, exp = [(0, frame(r, ""))], []
    for start, text in ((500, a), (5500, b), (10500, e)):
        s = typed(start, text); steps += [(t, frame(r, x)) for t, x in s]; exp.append({"t": s[-1][0], "text": text})
    scenario("typewriter", steps, exp, 15500)
    scenario("repeat", [(0, frame(r, "")), (500, frame(r, LINES[7])), (3500, frame(r, "")), (5200, frame(r, LINES[7])), (8200, frame(r, "")), (9400, frame(r, LINES[11]))], [{"t": 500, "text": LINES[7]}, {"t": 5200, "text": LINES[7]}, {"t": 9400, "text": LINES[11]}], 12500)
    steps, exp, t = [(0, frame(r, ""))], [], 500
    for i in (0, 11, 16, 7, 10): steps.append((t, frame(r, LINES[i]))); exp.append({"t": t, "text": LINES[i]}); t += 1500
    scenario("rapid", steps, exp, t + 1500)
    big = scene(W + 400, H + 40, random.Random(3), .45, 1.2); steps, exp = [], []
    for k in range(0, 12000, 100):
        x = 200 + int(180 * math.sin(k / 900)); bg = big.crop((x, 10, x + W, 10 + H)); text = "" if k < 600 else a if k < 4600 else b if k < 8600 else c; steps.append((k, frame(r, text, bg)))
    scenario("moving_background", steps, [{"t": 600, "text": a}, {"t": 4600, "text": b}, {"t": 8600, "text": c}], 12000)
    steps = [(0, frame(r, "")), (500, frame(r, b))]
    for k in range(1500, 7500, 500): im = frame(r, b); d = ImageDraw.Draw(im); d.polygon([(880, 130 + (k // 500 % 2) * 6), (896, 130 + (k // 500 % 2) * 6), (888, 140 + (k // 500 % 2) * 6)], fill=(230, 230, 230)); steps.append((k, im))
    scenario("blinking_arrow", steps + [(7600, frame(r, e))], [{"t": 500, "text": b}, {"t": 7600, "text": e}], 11000)
    return total


if __name__ == "__main__":
    if OUT.exists(): shutil.rmtree(OUT)
    print("ocr images:", ocr_set(), " auto frames:", auto_scenarios())
