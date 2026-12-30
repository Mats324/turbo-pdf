"""Disegna l'icona di turboPDF: un foglio con l'angolo piegato e un fulmine. Uso: python icona.py"""
from pathlib import Path
from PIL import Image, ImageDraw
S, K = 256, 4
def draw(n):
    im = Image.new("RGBA", (n, n), (0, 0, 0, 0)); d = ImageDraw.Draw(im); k = n / 256
    p = lambda l: [(x * k, y * k) for x, y in l]
    grad = Image.new("RGBA", (n, n))
    for y in range(n):
        t = y / n; ImageDraw.Draw(grad).line([(0, y), (n, y)], fill=(int(78 - 40 * t), int(124 - 45 * t), int(255 - 45 * t), 255))
    m = Image.new("L", (n, n)); ImageDraw.Draw(m).rounded_rectangle([12 * k, 12 * k, 244 * k, 244 * k], 56 * k, fill=255)
    im.paste(grad, (0, 0), m)
    d.polygon(p([(74, 50), (150, 50), (190, 90), (190, 206), (74, 206)]), fill=(255, 255, 255, 255))
    d.polygon(p([(150, 50), (190, 90), (150, 90)]), fill=(196, 210, 250, 255))
    d.polygon(p([(140, 98), (100, 156), (128, 156), (118, 192), (164, 134), (134, 134)]), fill=(38, 79, 210, 255))
    return im
big = draw(S * K)
sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
im = [big.resize((s, s), Image.LANCZOS) for s in sizes]
here = Path(__file__).parent
im[-1].save(here / "turbopdf.ico", sizes=[(s, s) for s in sizes], append_images=im[:-1]); im[-1].save(here / "turbopdf-256.png")
