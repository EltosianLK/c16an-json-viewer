//! Bảng màu và giao diện egui (tối / sáng) theo nhận diện c16an:
//! nền trung tính tương phản cao, viền 1px, màu nhấn cam `#E8912D` cho chọn/focus.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Theme, Visuals,
};

/// Cam c16an — màu nhấn (chọn dòng, focus, chữ "an" của logo).
pub const ACCENT: Color32 = Color32::from_rgb(0xE8, 0x91, 0x2D);
/// Navy c16an.
pub const NAVY: Color32 = Color32::from_rgb(0x0E, 0x2A, 0x47);
/// Biểu tượng logo c16an (PNG 256×256 trong thư mục `icon/`): icon cửa sổ + màn hình chào.
pub const LOGO_PNG: &[u8] = include_bytes!("../../../icon/c16an-256.png");

/// Phông chữ giao diện: Roboto (đủ dấu tiếng Việt, SIL OFL 1.1 — `assets/fonts/OFL.txt`).
const ROBOTO: &[u8] = include_bytes!("../../../assets/fonts/Roboto-Regular.ttf");
/// Phông chữ đơn cách cho dữ liệu JSON: Roboto Mono (SIL OFL 1.1).
const ROBOTO_MONO: &[u8] = include_bytes!("../../../assets/fonts/RobotoMono-Regular.ttf");
/// Chữ Hàn / Trung của bản dịch giao diện: Noto Sans CJK SC đã cắt chỉ còn các chữ dùng tới
/// (~165 KiB, SIL OFL 1.1 — `assets/fonts/OFL-NotoSansCJK.txt`; tạo bằng `tools/subset_cjk.py`).
const CJK: &[u8] = include_bytes!("../../../assets/fonts/CJK-subset.otf");

/// Roboto / Roboto Mono đứng đầu, rồi phông CJK; phông mặc định của egui giữ lại phía sau để
/// vẽ ký tự còn thiếu (biểu tượng, emoji).
fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    f.font_data
        .insert("CJK".into(), Arc::new(FontData::from_static(CJK)));
    for (name, family, bytes) in [
        ("Roboto", FontFamily::Proportional, ROBOTO),
        ("Roboto Mono", FontFamily::Monospace, ROBOTO_MONO),
    ] {
        f.font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        let list = f.families.entry(family).or_default();
        list.insert(0, name.into());
        list.insert(1, "CJK".into());
    }
    f
}

/// Nạp logo thành texture. `None` nếu PNG hỏng (logo chỉ để trang trí).
pub fn load_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let icon = eframe::icon_data::from_png_bytes(LOGO_PNG).ok()?;
    let size = [icon.width as usize, icon.height as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, &icon.rgba);
    Some(ctx.load_texture("c16an-logo", image, egui::TextureOptions::LINEAR))
}

/// Màu dùng khi vẽ cây, chi tiết, trạng thái — phụ thuộc chế độ sáng/tối.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Tên key / chỉ số.
    pub key: Color32,
    /// Giá trị chuỗi.
    pub string: Color32,
    /// Giá trị số.
    pub number: Color32,
    /// `true` / `false` / `null`.
    pub literal: Color32,
    /// Tóm tắt container `{n}` / `[n]` và nhóm dải.
    pub muted: Color32,
    /// Thông báo lỗi.
    pub error: Color32,
    /// Ghi chú cảnh báo (giá trị bị cắt ngắn…).
    pub warn: Color32,
    /// Nền dòng đang chọn.
    pub row_selected: Color32,
    /// Nền dòng khi rê chuột.
    pub row_hover: Color32,
    /// Chữ "c16" của logo.
    pub brand: Color32,
}

impl Palette {
    /// Bảng màu cho chế độ `theme`. Mọi màu chữ đạt tương phản ≥ 4.5:1 trên nền panel.
    pub fn of(theme: Theme) -> Self {
        match theme {
            Theme::Dark => Self {
                key: Color32::from_rgb(0x8C, 0xB4, 0xFF),
                string: Color32::from_rgb(0x9C, 0xD6, 0x7E),
                number: Color32::from_rgb(0xF2, 0xB1, 0x6B),
                literal: Color32::from_rgb(0xD4, 0x9B, 0xF0),
                muted: Color32::from_rgb(0x94, 0xA3, 0xB8),
                error: Color32::from_rgb(0xF8, 0x71, 0x71),
                warn: Color32::from_rgb(0xFB, 0xBF, 0x24),
                row_selected: Color32::from_rgba_unmultiplied(0xE8, 0x91, 0x2D, 56),
                row_hover: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 12),
                brand: Color32::WHITE,
            },
            Theme::Light => Self {
                key: Color32::from_rgb(0x1D, 0x4E, 0xD8),
                string: Color32::from_rgb(0x15, 0x80, 0x3D),
                number: Color32::from_rgb(0xB4, 0x53, 0x09),
                literal: Color32::from_rgb(0x7E, 0x22, 0xCE),
                muted: Color32::from_rgb(0x52, 0x5F, 0x73),
                error: Color32::from_rgb(0xB9, 0x1C, 0x1C),
                warn: Color32::from_rgb(0x92, 0x40, 0x0E),
                row_selected: Color32::from_rgba_unmultiplied(0xE8, 0x91, 0x2D, 64),
                row_hover: Color32::from_rgba_unmultiplied(0x0E, 0x2A, 0x47, 14),
                brand: NAVY,
            },
        }
    }
}

/// Cài giao diện tối và sáng cho `ctx` (gọi một lần khi khởi động).
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_visuals_of(Theme::Dark, visuals(Visuals::dark()));
    ctx.set_visuals_of(Theme::Light, visuals(Visuals::light()));
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 2.0);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
    });
}

/// Tinh chỉnh `base`: nền trung tính, viền 1px, màu nhấn cam cho chọn/rê/focus.
fn visuals(mut v: Visuals) -> Visuals {
    let (panel, field, selection) = if v.dark_mode {
        (
            Color32::from_rgb(0x15, 0x1C, 0x2C),
            Color32::from_rgb(0x0F, 0x17, 0x2A),
            0.45,
        )
    } else {
        (Color32::from_rgb(0xF7, 0xF8, 0xFA), Color32::WHITE, 0.35)
    };
    v.panel_fill = panel;
    v.window_fill = panel;
    v.extreme_bg_color = field;
    v.selection.bg_fill = ACCENT.gamma_multiply(selection);
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.8));
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(4);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roboto_draws_vietnamese_without_fallback() {
        // Chỉ giữ Roboto trong mỗi họ phông: có đủ glyph nghĩa là không cần phông dự phòng.
        let mut only = fonts();
        for list in only.families.values_mut() {
            list.truncate(1);
            assert!(list[0].starts_with("Roboto"));
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(only);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let text = "Nguyễn Thị Hương — số dư 1.200.000 ₫, Đắk Lắk, Ưu tiên";
        let ok = ctx.fonts_mut(|fonts| {
            [FontFamily::Proportional, FontFamily::Monospace]
                .into_iter()
                .all(|family| fonts.has_glyphs(&egui::FontId::new(14.0, family), text))
        });
        assert!(ok);
    }

    #[test]
    fn every_translation_and_guide_has_glyphs_in_roboto_or_cjk_subset() {
        // Chỉ giữ Roboto + phông CJK đã cắt: thiếu glyph nghĩa là phải chạy lại tools/subset_cjk.py.
        let mut only = fonts();
        for list in only.families.values_mut() {
            list.truncate(2);
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(only);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let names = jv_core::i18n::Lang::ALL.map(|l| l.native_name());
        let guides = jv_core::i18n::Lang::ALL.map(crate::help::guide);
        let texts = jv_core::i18n::catalog()
            .iter()
            .flatten()
            .chain(names.iter())
            .chain(guides.iter());
        let missing: Vec<&str> = ctx.fonts_mut(|fonts| {
            texts
                .copied()
                .filter(|text| {
                    // ☕ do phông emoji mặc định của egui vẽ; xuống dòng không cần glyph.
                    let drawn: String = text.chars().filter(|&c| c != '☕' && c != '\n').collect();
                    // Hướng dẫn hiện bằng phông mono nên kiểm cả hai họ phông.
                    [FontFamily::Proportional, FontFamily::Monospace]
                        .into_iter()
                        .any(|family| !fonts.has_glyphs(&egui::FontId::new(14.0, family), &drawn))
                })
                .collect()
        });
        assert!(missing.is_empty(), "thiếu glyph: {missing:?}");
    }

    #[test]
    fn embedded_logo_decodes() {
        let icon = eframe::icon_data::from_png_bytes(LOGO_PNG).unwrap();
        assert_eq!((icon.width, icon.height), (256, 256));
    }

    /// Tỉ lệ tương phản WCAG giữa hai màu (đã bỏ alpha).
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let ch = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_colors_meet_wcag_aa_on_panel_and_field() {
        for (theme, base) in [
            (Theme::Dark, Visuals::dark()),
            (Theme::Light, Visuals::light()),
        ] {
            let v = visuals(base);
            let p = Palette::of(theme);
            for bg in [v.panel_fill, v.extreme_bg_color] {
                for (name, fg) in [
                    ("key", p.key),
                    ("string", p.string),
                    ("number", p.number),
                    ("literal", p.literal),
                    ("muted", p.muted),
                    ("error", p.error),
                    ("warn", p.warn),
                ] {
                    let r = contrast(fg, bg);
                    assert!(r >= 4.5, "{theme:?} {name}: {r:.2} < 4.5");
                }
            }
        }
    }
}
