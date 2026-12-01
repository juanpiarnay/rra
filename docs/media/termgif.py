"""Render a terminal session to an animated GIF (used for the README).

    python3 docs/media/termgif.py docs/media/quickstart.json docs/media/quickstart.gif

The session file lists steps: {"cmd": "..."} is typed, {"out": [[color, text], ...]} is one
output line printed at once (a plain string is one white span), {"pause": ms} waits. The outputs
are copied from real runs (examples/quickstart/demo.sh, case-studies/node-semver/run.sh).
"""
import json
import sys

from PIL import Image, ImageDraw, ImageFont

COLORS = {
    "fg": "#e6edf3", "dim": "#8b949e", "green": "#7ee787", "red": "#ff7b72",
    "yellow": "#e3b341", "blue": "#79c0ff", "bg": "#0d1117", "bar": "#161b22",
}
FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"


def main(src, dst):
    session = json.load(open(src))
    size, line_h, pad, top = 15, 22, 22, 46
    font = ImageFont.truetype(FONT, size)
    cw = font.getlength("M")
    lines = []  # rendered lines so far: list of [color, text] spans
    width_chars = session.get("cols", 100)
    rows = session.get("rows", 18)
    W, H = int(pad * 2 + cw * width_chars), top + line_h * rows + pad
    frames, durations = [], []

    def draw(cursor=False):
        img = Image.new("RGB", (W, H), COLORS["bg"])
        d = ImageDraw.Draw(img)
        d.rectangle([0, 0, W, 32], fill=COLORS["bar"])
        for i, c in enumerate(["#ff5f56", "#ffbd2e", "#27c93f"]):
            d.ellipse([16 + i * 20, 10, 28 + i * 20, 22], fill=c)
        title = session.get("title", "")
        d.text((W / 2 - font.getlength(title) / 2, 8), title, font=font, fill=COLORS["dim"])
        visible = lines[-rows:]
        for r, spans in enumerate(visible):
            x, y = pad, top + r * line_h
            for color, text in spans:
                d.text((x, y), text, font=font, fill=COLORS[color])
                x += font.getlength(text)
            if cursor and r == len(visible) - 1:
                d.rectangle([x + 1, y + 2, x + cw - 1, y + size + 3], fill=COLORS["fg"])
        return img

    def snap(ms, cursor=False):
        frames.append(draw(cursor))
        durations.append(ms)

    for step in session["steps"]:
        if "cmd" in step:
            lines.append([["green", "$ "], ["fg", ""]])
            text, i = step["cmd"], 0
            snap(350, cursor=True)
            while i < len(text):
                i = min(len(text), i + 3)
                lines[-1][1][1] = text[:i]
                snap(28, cursor=True)
            snap(320, cursor=True)
        elif "out" in step:
            spans = step["out"]
            lines.append([["fg", spans]] if isinstance(spans, str) else [list(s) for s in spans])
            snap(step.get("ms", 90))
        elif "pause" in step:
            durations[-1] += step["pause"]
    lines.append([["green", "$ "]])
    snap(4500, cursor=True)

    palette = frames[-1].quantize(colors=64, method=Image.Quantize.MEDIANCUT)  # the last frame has every color
    quantized = [f.quantize(palette=palette, dither=Image.Dither.NONE) for f in frames]
    quantized[0].save(dst, save_all=True, append_images=quantized[1:], duration=durations,
                      loop=0, optimize=True, disposal=1)
    print(f"{dst}: {len(frames)} frames, {W}x{H}, {sum(durations) / 1000:.1f} s")


if __name__ == "__main__":
    main(*sys.argv[1:3])
