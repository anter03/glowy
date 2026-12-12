"""Extract pixel-clean transparent Glowy mascot sprites from the 2x2 reference sheet.

Uses 2D polynomial background modeling (to eliminate corner vignetting and JPEG
noise), perimeter flood-fill for a 100% opaque character silhouette (preserving
dark eyes and mouth), and pure additive light unmixing for outer glow, stars,
and particles so zero dark-slate fringes remain on light or dark desktops.
"""

from collections import deque
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

SPRITE_SIZE = 256
QUADRANTS = {
    "idle": (0, 0),
    "thinking": (1, 0),
    "request": (0, 1),
    "done": (1, 1),
}


def fit_background_field(rgb: np.ndarray) -> np.ndarray:
    """Fits a smooth quadratic 2D RGB surface to the outer border strip."""
    h, w, _ = rgb.shape
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    yn = yy / max(h - 1, 1)
    xn = xx / max(w - 1, 1)

    margin = max(12, min(h, w) // 18)
    border_mask = (
        (yy < margin) | (yy >= h - margin) | (xx < margin) | (xx >= w - margin)
    )

    bx = xn[border_mask]
    by = yn[border_mask]
    A = np.stack([np.ones_like(bx), bx, by, bx * bx, bx * by, by * by], axis=1)
    A_full = np.stack(
        [np.ones_like(xn), xn, yn, xn * xn, xn * yn, yn * yn], axis=-1
    )

    bg = np.zeros_like(rgb)
    for c in range(3):
        vals = rgb[:, :, c][border_mask]
        coeffs, _, _, _ = np.linalg.lstsq(A, vals, rcond=None)
        bg[:, :, c] = np.tensordot(A_full, coeffs, axes=([-1], [0]))
    return np.clip(bg, 0.0, 1.0)


def largest_connected_component(binary: np.ndarray) -> np.ndarray:
    """Keeps only the main character component (closest/largest near center)."""
    h, w = binary.shape
    visited = np.zeros((h, w), dtype=bool)
    best_pixels = []

    for y in range(h):
        for x in range(w):
            if binary[y, x] and not visited[y, x]:
                comp = []
                q = deque([(y, x)])
                visited[y, x] = True
                while q:
                    cy, cx = q.popleft()
                    comp.append((cy, cx))
                    for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
                        if 0 <= ny < h and 0 <= nx < w and binary[ny, nx] and not visited[ny, nx]:
                            visited[ny, nx] = True
                            q.append((ny, nx))
                if len(comp) > len(best_pixels):
                    best_pixels = comp

    out = np.zeros((h, w), dtype=bool)
    for py, px in best_pixels:
        out[py, px] = True
    return out


def fill_interior_holes(mask: np.ndarray) -> np.ndarray:
    """Flood-fills background from ALL four borders so enclosed eyes/mouth stay solid."""
    h, w = mask.shape
    exterior = np.zeros((h, w), dtype=bool)
    q = deque()

    for x in range(w):
        for y in (0, h - 1):
            if not mask[y, x] and not exterior[y, x]:
                exterior[y, x] = True
                q.append((y, x))
    for y in range(h):
        for x in (0, w - 1):
            if not mask[y, x] and not exterior[y, x]:
                exterior[y, x] = True
                q.append((y, x))

    while q:
        cy, cx = q.popleft()
        for ny, nx in ((cy - 1, cx), (cy + 1, cx), (cy, cx - 1), (cy, cx + 1)):
            if 0 <= ny < h and 0 <= nx < w and not mask[ny, nx] and not exterior[ny, nx]:
                exterior[ny, nx] = True
                q.append((ny, nx))

    return ~exterior


def extract_sprite(quad_img: Image.Image) -> Image.Image:
    # Work at 512x512 for fast, crisp flood-fill before final 256x256 Lanczos downsample.
    work_img = quad_img.convert("RGB").resize((512, 512), Image.LANCZOS)
    rgb = np.asarray(work_img).astype(np.float32) / 255.0
    h, w, _ = rgb.shape

    bg = fit_background_field(rgb)
    diff = rgb - bg
    pos_diff = np.maximum(diff, 0.0)
    color_dist = np.linalg.norm(diff, axis=2)
    bright_lift = np.max(pos_diff, axis=2)

    # 1. Character silhouette: the painted body has a bright rim light (>0.36 lift above bg),
    # whereas the soft ambient halo stays below 0.36 and belongs to pure additive glow.
    raw_body = bright_lift > 0.36
    # Slight morphological close to bridge thin rim segments before hole fill.
    closed_img = (
        Image.fromarray((raw_body * 255).astype(np.uint8), "L")
        .filter(ImageFilter.MaxFilter(5))
        .filter(ImageFilter.MinFilter(5))
    )
    main_body = largest_connected_component(np.asarray(closed_img) > 127)
    solid_body = fill_interior_holes(main_body)

    # Erode 2px and feather 1.8px so the silhouette edge tucks cleanly inside the bright rim.
    eroded = (
        Image.fromarray((solid_body * 255).astype(np.uint8), "L")
        .filter(ImageFilter.MinFilter(5))
        .filter(ImageFilter.GaussianBlur(1.8))
    )
    body_alpha = np.asarray(eroded).astype(np.float32) / 255.0

    # 2. Pure additive outer glow & sparkles (zero background slate mixed in!).
    noise_floor = 0.035
    clean_light = np.maximum(pos_diff - noise_floor, 0.0) / (1.0 - noise_floor)
    glow_alpha = np.clip(np.max(clean_light, axis=2) * 1.45, 0.0, 1.0)
    # Radial vignette near quadrant edges so nothing ever touches the border.
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    edge_dist = np.minimum(
        np.minimum(xx, w - 1 - xx), np.minimum(yy, h - 1 - yy)
    )
    edge_fade = np.clip((edge_dist - 10.0) / 28.0, 0.0, 1.0)
    glow_alpha *= edge_fade

    safe_ga = np.maximum(glow_alpha, 1e-4)[..., None]
    glow_rgb = np.clip(clean_light / safe_ga, 0.0, 1.0)

    # 3. Composite solid painted body over pure additive glow.
    out_alpha = body_alpha + glow_alpha * (1.0 - body_alpha)
    safe_oa = np.maximum(out_alpha, 1e-4)[..., None]
    w_body = body_alpha[..., None]
    w_glow = (glow_alpha * (1.0 - body_alpha))[..., None]
    out_rgb = np.clip((rgb * w_body + glow_rgb * w_glow) / safe_oa, 0.0, 1.0)

    rgba = np.dstack([out_rgb, np.clip(out_alpha, 0.0, 1.0)])
    sprite = Image.fromarray((rgba * 255.0).astype(np.uint8), "RGBA")

    # Center around the solid body bounding box (with room for sparkles/VFX above).
    ys, xs = np.where(out_alpha > 0.04)
    x0, x1, y0, y1 = int(xs.min()), int(xs.max()), int(ys.min()), int(ys.max())
    side = int(max(x1 - x0, y1 - y0) * 1.14)
    cx, cy = (x0 + x1) // 2, (y0 + y1) // 2
    canvas = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    crop = sprite.crop((x0, y0, x1 + 1, y1 + 1))
    canvas.paste(crop, (side // 2 - (cx - x0), side // 2 - (cy - y0)))
    return canvas.resize((SPRITE_SIZE, SPRITE_SIZE), Image.LANCZOS)


def amber_working_variant(thinking_sprite: Image.Image) -> Image.Image:
    """Derives the warm energetic amber `working` sprite from `thinking`."""
    rgb = thinking_sprite.convert("RGB")
    alpha = thinking_sprite.split()[-1]
    h, s, v = rgb.convert("HSV").split()
    h = h.point(lambda x: (x - 10) % 256)
    s = s.point(lambda x: min(255, int(x * 1.28)))
    shifted = Image.merge("HSV", (h, s, v)).convert("RGB")
    shifted.putalpha(alpha)
    return shifted


def build_preview(sprites: dict, path: Path) -> None:
    order = ["idle", "thinking", "working", "request", "done"]
    cell = SPRITE_SIZE
    sheet = Image.new("RGBA", (cell * len(order), cell * 2), (0, 0, 0, 255))
    rows = [(24, 27, 34, 255), (236, 240, 246, 255)]
    for r, color in enumerate(rows):
        sheet.paste(Image.new("RGBA", (cell * len(order), cell), color), (0, r * cell))
        for i, name in enumerate(order):
            sheet.alpha_composite(sprites[name], (i * cell, r * cell))
    sheet.convert("RGB").save(path)


def main() -> None:
    src, out_dir = Path(sys.argv[1]), Path(sys.argv[2])
    preview = Path(sys.argv[3]) if len(sys.argv) > 3 else None
    out_dir.mkdir(parents=True, exist_ok=True)

    sheet = Image.open(src).convert("RGB")
    w, h = sheet.size
    qw, qh = w // 2, h // 2

    sprites = {}
    for name, (qx, qy) in QUADRANTS.items():
        quad = sheet.crop((qx * qw, qy * qh, (qx + 1) * qw, (qy + 1) * qh))
        sprites[name] = extract_sprite(quad)
    sprites["working"] = amber_working_variant(sprites["thinking"])

    for name, img in sprites.items():
        out_file = out_dir / f"{name}.webp"
        img.save(out_file, "WEBP", lossless=True, quality=100, method=6)
        print(f"{name}.webp: {out_file.stat().st_size} bytes")

    if preview:
        build_preview(sprites, preview)
        print(f"preview: {preview}")


if __name__ == "__main__":
    main()
