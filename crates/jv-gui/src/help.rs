//! Trang trợ giúp nhúng sẵn trong exe (bản phát hành chỉ có một file exe): hướng dẫn nhanh theo
//! ngôn ngữ giao diện, bảng phím tắt và giấy phép (MIT + SIL OFL của các phông nhúng).

use jv_core::i18n::Lang;

/// Trang đang mở trong cửa sổ Trợ giúp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpPage {
    /// Hướng dẫn nhanh (`assets/guide/<mã ngôn ngữ>.txt`).
    Guide,
    /// Bảng phím tắt.
    Shortcuts,
    /// Giấy phép của chương trình và các phông chữ nhúng.
    Licenses,
}

/// Hướng dẫn nhanh bằng ngôn ngữ `lang`.
pub fn guide(lang: Lang) -> &'static str {
    match lang {
        Lang::Vi => include_str!("../../../assets/guide/vi.txt"),
        Lang::En => include_str!("../../../assets/guide/en.txt"),
        Lang::Ko => include_str!("../../../assets/guide/ko.txt"),
        Lang::Zh => include_str!("../../../assets/guide/zh.txt"),
        Lang::Fr => include_str!("../../../assets/guide/fr.txt"),
        Lang::Es => include_str!("../../../assets/guide/es.txt"),
    }
}

/// Toàn văn giấy phép: chương trình (MIT), Roboto / Roboto Mono và Noto Sans CJK (SIL OFL 1.1 —
/// OFL cho phép kèm giấy phép ngay trong chương trình, miễn người dùng xem được dễ dàng).
pub const LICENSES: &str = concat!(
    "c16an JSON Viewer\n\n",
    include_str!("../../../LICENSE"),
    "\n----------------------------------------\n",
    "Roboto, Roboto Mono\n\n",
    include_str!("../../../assets/fonts/OFL.txt"),
    "\n----------------------------------------\n",
    "Noto Sans CJK (subset)\n\n",
    include_str!("../../../assets/fonts/OFL-NotoSansCJK.txt"),
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_has_its_own_guide_and_licenses_are_complete() {
        assert!(guide(Lang::Vi).contains("Trợ giúp"));
        assert!(guide(Lang::En).contains("Help menu"));
        assert!(guide(Lang::Ko).contains("도움말"));
        assert!(guide(Lang::Zh).contains("帮助"));
        assert!(guide(Lang::Fr).contains("menu Aide"));
        assert!(guide(Lang::Es).contains("menú Ayuda"));
        for needle in [
            "MIT License",
            "Roboto",
            "Noto Sans CJK",
            "SIL OPEN FONT LICENSE",
        ] {
            assert!(LICENSES.contains(needle), "thiếu {needle}");
        }
    }
}
