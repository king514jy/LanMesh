from PIL import Image, ImageDraw

def generate_ocr_icon():
    size = (48, 48)
    img = Image.new("RGBA", size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    color = (81, 81, 81, 255) # 石墨深灰
    width = 3

    # 4个取景角 (Viewfinder Corners)
    # 左上角
    draw.line([(8, 16), (8, 8), (16, 8)], fill=color, width=width)
    # 右上角
    draw.line([(32, 8), (40, 8), (40, 16)], fill=color, width=width)
    # 左下角
    draw.line([(8, 32), (8, 40), (16, 40)], fill=color, width=width)
    # 右下角
    draw.line([(32, 40), (40, 40), (40, 32)], fill=color, width=width)

    # 中间的文字排版识别条 (Text scanning lines)
    # 第一行
    draw.rounded_rectangle([15, 17, 33, 20], radius=1, fill=color)
    # 第二行
    draw.rounded_rectangle([15, 23, 29, 26], radius=1, fill=color)
    # 第三行
    draw.rounded_rectangle([15, 29, 31, 32], radius=1, fill=color)

    img.save("crates/mesh-screenshot/assets/icons/ocr.png", "PNG")
    print("Generated ocr.png successfully!")

if __name__ == "__main__":
    generate_ocr_icon()
