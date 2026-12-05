"""The brand pictures of the repository (logo SVG, social preview).

The mark itself is drawn by the program (`src/logo.rs`): this script only writes
the vector copy and the 1280x640 card GitHub shows at the top of the page.

    python tools/make-brand.py

It needs Pillow (`pip install pillow`); the maintainer runs it by hand, a build
of the app never calls it.
"""

from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

PROJECT = Path(__file__).resolve().parent.parent
ASSETS = PROJECT / "assets"
FONTS = Path(r"C:\Windows\Fonts")

# The colours of the mark (the same numbers as src/logo.rs).
GRADIENT_FROM = (0x63, 0x66, 0xF1)
GRADIENT_TO = (0x06, 0xB6, 0xD4)
BACKGROUND = (0x0F, 0x11, 0x17)
INK = (0xF2, 0xF4, 0xF8)
MUTED = (0xB1, 0xBC, 0xCE)


def gradient_pixel(t: float) -> tuple[int, int, int]:
    t = min(max(t, 0.0), 1.0)
    return tuple(
        round(GRADIENT_FROM[channel] + (GRADIENT_TO[channel] - GRADIENT_FROM[channel]) * t)
        for channel in range(3)
    )


def load_font(name: str, size: int) -> ImageFont.FreeTypeFont:
    path = FONTS / name
    if path.is_file():
        return ImageFont.truetype(str(path), size)
    return ImageFont.truetype("DejaVuSans.ttf", size)


def write_svg() -> None:
    """The vector copy of the mark: badge, three dots, the head of the arrow."""
    svg = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1" width="1024" height="1024">
  <defs>
    <linearGradient id="flowget" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#6366F1"/>
      <stop offset="1" stop-color="#06B6D4"/>
    </linearGradient>
  </defs>
  <rect x="0.02" y="0.02" width="0.96" height="0.96" rx="0.2112" fill="url(#flowget)"/>
  <circle cx="0.5" cy="0.137" r="0.052" fill="#FFFFFF"/>
  <circle cx="0.5" cy="0.322" r="0.052" fill="#FFFFFF"/>
  <circle cx="0.5" cy="0.507" r="0.052" fill="#FFFFFF"/>
  <path d="M0.235 0.640 L0.765 0.640 L0.5 0.935 Z" fill="#FFFFFF"/>
</svg>
"""
    (ASSETS / "logo.svg").write_text(svg, encoding="utf-8")
    print(ASSETS / "logo.svg")


def rounded_card(width: int, height: int, radius: int, gradient: tuple[int, int, int]) -> Image.Image:
    """A card filled with a soft vertical gradient of the given colour."""
    card = Image.new("RGB", (width, height), gradient)
    pixels = card.load()
    for y in range(height):
        shade = 1.0 + (0.10 * (y / height)) - 0.04
        for x in range(width):
            r, g, b = gradient
            pixels[x, y] = (
                min(255, int(r * shade)),
                min(255, int(g * shade)),
                min(255, int(b * shade)),
            )
    mask = Image.new("L", (width, height), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, width - 1, height - 1], radius=radius, fill=255)
    card.putalpha(mask)
    return card


def social_preview() -> None:
    width, height = 1280, 640
    card = Image.new("RGBA", (width, height), BACKGROUND + (255,))
    # Two soft glows of the brand colours, the way the logo sits on them.
    glow = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    draw = ImageDraw.Draw(glow)
    for centre, radius, colour in (
        ((220, 120), 420, GRADIENT_FROM + (60,)),
        ((1050, 560), 380, GRADIENT_TO + (55,)),
    ):
        for step in range(radius, 0, -8):
            alpha = int(colour[3] * (1 - step / radius) ** 2)
            draw.ellipse(
                [centre[0] - step, centre[1] - step, centre[0] + step, centre[1] + step],
                fill=colour[:3] + (alpha,),
            )
    card = Image.alpha_composite(card, glow)

    # The mark, from the picture the app itself draws.
    logo = Image.open(ASSETS / "logo-1024.png").convert("RGBA")
    logo = logo.resize((300, 300), Image.LANCZOS)
    card.alpha_composite(logo, (92, 170))

    draw = ImageDraw.Draw(card)
    draw.text((448, 196), "FlowGet", font=load_font("segoeuib.ttf", 118), fill=INK)
    draw.text(
        (452, 340),
        "A download manager for Windows, built in Rust",
        font=load_font("segoeui.ttf", 34),
        fill=MUTED,
    )

    # The facts of the project, in pills.
    pills = ["IDM-style UI", "HLS + AES-128", "Browser capture", "115 tests"]
    x = 452
    font = load_font("segoeuib.ttf", 22)
    for text in pills:
        text_width = draw.textlength(text, font=font)
        box = [x, 420, x + text_width + 34, 464]
        draw.rounded_rectangle(box, radius=22, fill=(0x1C, 0x21, 0x2C, 255), outline=(0x33, 0x3B, 0x4A, 255))
        draw.text((x + 17, 430), text, font=font, fill=(0xC9, 0xD3, 0xE2))
        x += text_width + 50

    draw.text(
        (452, 512),
        "github.com/zougar99/flowget",
        font=load_font("segoeui.ttf", 24),
        fill=(0x7C, 0x89, 0x9C),
    )
    (ASSETS / "social-preview.png").parent.mkdir(parents=True, exist_ok=True)
    card.convert("RGB").save(ASSETS / "social-preview.png", optimize=True)
    print(ASSETS / "social-preview.png")


def main() -> None:
    ASSETS.mkdir(exist_ok=True)
    write_svg()
    social_preview()


if __name__ == "__main__":
    main()
