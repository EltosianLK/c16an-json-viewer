"""Cắt font Noto Sans CJK SC chỉ còn các chữ Hàn / Trung dùng trong bảng dịch giao diện.

Chạy lại mỗi khi sửa `crates/jv-core/src/i18n/catalog.rs` hoặc `assets/guide/*.txt` (test `theme::tests` báo thiếu glyph):

    pip install fonttools
    python3 tools/subset_cjk.py /đường/dẫn/NotoSansCJK-Regular.ttc

Font gốc: https://github.com/notofonts/noto-cjk (SIL OFL 1.1; gói Debian/Ubuntu `fonts-noto-cjk`).
Kết quả: `assets/fonts/CJK-subset.otf` (đổi tên họ font theo điều kiện của OFL cho bản sửa đổi).
"""
import pathlib
import re
import sys

from fontTools import subset
from fontTools.ttLib import TTCollection, TTFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
SC_INDEX = 2  # "Noto Sans CJK SC" trong NotoSansCJK-Regular.ttc
FAMILY = "c16an CJK subset"


def wanted_chars():
    """Ký tự trong bảng dịch, tên ngôn ngữ và hướng dẫn nhúng mà Roboto (font chính) không có."""
    text = (ROOT / "crates/jv-core/src/i18n/catalog.rs").read_text(encoding="utf-8")
    text += (ROOT / "crates/jv-core/src/i18n.rs").read_text(encoding="utf-8")
    for guide in sorted((ROOT / "assets/guide").glob("*.txt")):
        text += guide.read_text(encoding="utf-8")
    covered = set()
    for name in ["Roboto-Regular.ttf", "RobotoMono-Regular.ttf"]:
        font = TTFont(ROOT / "assets/fonts" / name)
        covered |= set(font.getBestCmap())
    chars = {c for c in text if ord(c) > 127 and ord(c) not in covered}
    return "".join(sorted(chars))


def main():
    source = sys.argv[1] if len(sys.argv) > 1 else "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"
    font = TTCollection(source).fonts[SC_INDEX]
    chars = wanted_chars()
    options = subset.Options()
    options.layout_features = ["*"]
    options.name_IDs = ["*"]
    options.notdef_outline = True
    sub = subset.Subsetter(options)
    sub.populate(text=chars)
    sub.subset(font)
    for record in font["name"].names:
        if record.nameID in (1, 4, 16):
            record.string = FAMILY
        elif record.nameID == 6:
            record.string = FAMILY.replace(" ", "")
    out = ROOT / "assets/fonts/CJK-subset.otf"
    font.save(out)
    print(f"{len(chars)} ký tự → {out} ({out.stat().st_size // 1024} KiB)")


if __name__ == "__main__":
    main()
