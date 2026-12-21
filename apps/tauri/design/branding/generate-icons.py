"""Export tightly fitted app icons while preserving the approved source PNG.

Run with: python apps/tauri/design/branding/generate-icons.py
Requires Pillow and the installed Tauri CLI in apps/tauri/node_modules.
"""

from pathlib import Path
import hashlib
import subprocess
import shutil
import tempfile

from PIL import Image, ImageDraw


HERE = Path(__file__).resolve().parent
APP = HERE.parents[1]
SOURCE = HERE / "lanmesh-crab-blue-1024.png"
FITTED = HERE / "lanmesh-crab-blue-icon-1024.png"
MACOS_MASTER = HERE / "lanmesh-crab-blue-macos-1024.png"
ICONS = APP / "src-tauri/icons"
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]


def save_image(image, destination, **options):
    replacement = destination.with_name(destination.stem + ".new" + destination.suffix)
    image.save(replacement, **options)
    replacement.replace(destination)


def copy_asset(source, destination):
    replacement = destination.with_name(destination.name + ".new")
    shutil.copyfile(source, replacement)
    replacement.replace(destination)


def build_macos_white_icon(cropped: Image.Image) -> Image.Image:
    """Build a 1024x1024 macOS icon with a pure white squircle tile."""
    ss = 4
    tile_hi = Image.new("RGBA", (824 * ss, 824 * ss), (0, 0, 0, 0))
    draw = ImageDraw.Draw(tile_hi)
    draw.rounded_rectangle(
        (0, 0, 824 * ss - 1, 824 * ss - 1),
        radius=185 * ss,
        fill=(255, 255, 255, 255),
    )
    tile = tile_hi.resize((824, 824), Image.Resampling.LANCZOS)

    canvas = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    canvas.paste(tile, (100, 100), tile)

    crab_scale = 640 / max(cropped.size)
    crab = cropped.resize(
        (round(cropped.width * crab_scale), round(cropped.height * crab_scale)),
        Image.Resampling.LANCZOS,
    )
    crab_layer = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    crab_layer.paste(crab, ((1024 - crab.width) // 2, (1024 - crab.height) // 2))
    return Image.alpha_composite(canvas, crab_layer)


def main():
    source_hash = hashlib.sha256(SOURCE.read_bytes()).hexdigest()
    source = Image.open(SOURCE).convert("RGBA")
    # Generated transparency contains faint stray pixels. Ignore these when
    # finding the real silhouette, rather than letting them preserve padding.
    alpha = source.getchannel("A")
    mask = alpha.point(lambda value: 255 if value > 8 else 0)
    bounds = mask.getbbox()
    if bounds is None:
        raise ValueError("The logo has no visible pixels")
    source.putalpha(alpha.point(lambda value: value if value > 8 else 0))
    cropped = source.crop(bounds)
    scale = 1020 / max(cropped.size)
    fitted = cropped.resize(
        (round(cropped.width * scale), round(cropped.height * scale)),
        Image.Resampling.LANCZOS,
    )
    master = Image.new("RGBA", (1024, 1024))
    master.paste(fitted, ((1024 - fitted.width) // 2, (1024 - fitted.height) // 2))
    save_image(master, FITTED)

    cli = APP / "node_modules/.bin/tauri.cmd"
    if not cli.exists():
        cli = APP / "node_modules/.bin/tauri"
    # Generate separately so readers (including development watchers) never
    # see partially written icon files or prevent truncating mapped assets.
    with tempfile.TemporaryDirectory(prefix="icon-export-", dir=HERE) as temporary:
        output = Path(temporary)
        subprocess.run([str(cli), "icon", str(FITTED), "--output", str(output)], check=True)
        for asset in output.rglob("*"):
            if asset.is_file():
                destination = ICONS / asset.relative_to(output)
                destination.parent.mkdir(parents=True, exist_ok=True)
                copy_asset(asset, destination)

    macos_icon = build_macos_white_icon(cropped)
    save_image(macos_icon, MACOS_MASTER)
    with tempfile.TemporaryDirectory(prefix="icon-mac-export-", dir=HERE) as mac_temp:
        mac_out = Path(mac_temp)
        subprocess.run([str(cli), "icon", str(MACOS_MASTER), "--output", str(mac_out)], check=True)
        copy_asset(mac_out / "icon.icns", ICONS / "icon.icns")

    # Include exact Windows DPI sizes that the default CLI export omits.
    save_image(master, ICONS / "icon.ico", sizes=[(size, size) for size in SIZES])
    for size in SIZES:
        save_image(master.resize((size, size), Image.Resampling.LANCZOS), ICONS / f"{size}x{size}.png")
    for filename, size in [("app-icon.png", 512), ("favicon.png", 32)]:
        save_image(master.resize((size, size), Image.Resampling.LANCZOS), APP / "public" / filename)
    copy_asset(ICONS / "icon.ico", APP / "public/favicon.ico")
    tide_logo_dir = APP / "src/themes/packages/tide/assets/home"
    if tide_logo_dir.exists():
        copy_asset(FITTED, tide_logo_dir / "logo.png")

    preview = Image.new("RGB", (720, 240), "#f4f4f5")
    draw = ImageDraw.Draw(preview)
    draw.rectangle((0, 120, 720, 240), fill="#202328")
    for index, size in enumerate([16, 20, 24, 32, 48, 64]):
        icon = master.resize((size, size), Image.Resampling.LANCZOS)
        x = 35 + index * 112
        for y in [25, 145]:
            preview.paste(icon, (x, y), icon)
            draw.text((x, y + size + 6), f"{size} px", fill="#111111" if y == 25 else "#eeeeee")
    save_image(preview, HERE / "tray-size-preview.png")
    assert hashlib.sha256(SOURCE.read_bytes()).hexdigest() == source_hash
    assert set((size, size) for size in SIZES) == Image.open(ICONS / "icon.ico").ico.sizes()
    print(f"Original preserved. Cropped {bounds}; fitted subject: {fitted.size} on 1024x1024.")


if __name__ == "__main__":
    main()
