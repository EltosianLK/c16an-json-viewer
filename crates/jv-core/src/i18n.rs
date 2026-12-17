//! Đa ngôn ngữ kiểu gettext: **khoá là chính câu tiếng Việt** trong mã nguồn, bảng
//! [`catalog`] cho bản tiếng Anh / Hàn / Trung / Pháp / Tây Ban Nha. Chuỗi có tham số dùng chỗ trống đánh số `{0}`,
//! `{1}`… (trật tự từ mỗi ngôn ngữ một khác) qua macro [`crate::tr!`].
//!
//! Ngôn ngữ hiện tại lưu **theo luồng**: giao diện đặt cho luồng UI, job nền thừa hưởng lúc
//! tạo; dòng lệnh không đặt gì nên luôn là tiếng Việt. Chưa có bản dịch thì trả lại câu gốc.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::{Display, Write};
use std::sync::OnceLock;

mod catalog;

/// Ngôn ngữ giao diện.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// Tiếng Việt (ngôn ngữ gốc của mã nguồn).
    #[default]
    Vi,
    /// Tiếng Anh.
    En,
    /// Tiếng Hàn.
    Ko,
    /// Tiếng Trung giản thể.
    Zh,
    /// Tiếng Pháp.
    Fr,
    /// Tiếng Tây Ban Nha.
    Es,
}

impl Lang {
    /// Mọi ngôn ngữ, theo thứ tự cột của bảng dịch.
    pub const ALL: [Lang; 6] = [Lang::Vi, Lang::En, Lang::Ko, Lang::Zh, Lang::Fr, Lang::Es];

    /// Tên ngôn ngữ viết bằng chính ngôn ngữ đó (cho menu chọn).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Vi => "Tiếng Việt",
            Lang::En => "English",
            Lang::Ko => "한국어",
            Lang::Zh => "简体中文",
            Lang::Fr => "Français",
            Lang::Es => "Español",
        }
    }

    /// Mã ngắn (`vi`, `en`, `ko`, `zh`, `fr`, `es`) để lưu cấu hình.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Vi => "vi",
            Lang::En => "en",
            Lang::Ko => "ko",
            Lang::Zh => "zh",
            Lang::Fr => "fr",
            Lang::Es => "es",
        }
    }

    /// Ngược của [`Lang::code`] (bỏ khoảng trắng, không phân biệt hoa thường).
    pub fn from_code(code: &str) -> Option<Lang> {
        let code = code.trim();
        Lang::ALL
            .into_iter()
            .find(|l| l.code().eq_ignore_ascii_case(code))
    }

    /// Dấu phân cách hàng nghìn (tiếng Pháp: khoảng trắng không ngắt dòng).
    pub fn thousands_separator(self) -> char {
        match self {
            Lang::Vi | Lang::Es => '.',
            Lang::En | Lang::Ko | Lang::Zh => ',',
            Lang::Fr => '\u{a0}',
        }
    }

    fn column(self) -> usize {
        self as usize
    }
}

thread_local! {
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::Vi) };
}

/// Đặt ngôn ngữ cho luồng hiện tại.
pub fn set_lang(lang: Lang) {
    CURRENT.with(|c| c.set(lang));
}

/// Ngôn ngữ của luồng hiện tại.
pub fn lang() -> Lang {
    CURRENT.with(Cell::get)
}

/// Cả bảng dịch: mỗi hàng `[vi, en, ko, zh, fr, es]` (giao diện dùng để kiểm tra phông chữ đủ glyph).
pub fn catalog() -> &'static [[&'static str; 6]] {
    catalog::ENTRIES
}

/// Bảng tra: câu tiếng Việt → hàng bản dịch.
fn table() -> &'static HashMap<&'static str, &'static [&'static str; 6]> {
    static TABLE: OnceLock<HashMap<&'static str, &'static [&'static str; 6]>> = OnceLock::new();
    TABLE.get_or_init(|| catalog::ENTRIES.iter().map(|row| (row[0], row)).collect())
}

/// Đánh dấu khoá dịch trong hằng số (nơi không gọi được [`t`]); trả nguyên câu, dịch bằng
/// [`t`] lúc hiển thị. Test quét mã nguồn dựa vào dấu này.
pub const fn k(vi: &'static str) -> &'static str {
    vi
}

/// Bản dịch của câu `vi` theo ngôn ngữ `lang`; không có thì trả `vi`.
pub fn translate(lang: Lang, vi: &str) -> &str {
    if lang == Lang::Vi {
        return vi;
    }
    table().get(vi).map_or(vi, |row| row[lang.column()])
}

/// Bản dịch của câu `vi` theo ngôn ngữ của luồng hiện tại.
pub fn t(vi: &str) -> &str {
    translate(lang(), vi)
}

/// Thay `{0}`, `{1}`… trong `template` bằng `args`; chỗ trống không có tham số giữ nguyên.
pub fn fill(template: &str, args: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(template.len() + 16 * args.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let arg = after
            .find('}')
            .and_then(|close| Some((after[..close].parse::<usize>().ok()?, close)))
            .and_then(|(i, close)| Some((args.get(i)?, close)));
        match arg {
            Some((value, close)) => {
                // Ghi vào String không lỗi được.
                let _ = write!(out, "{value}");
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Câu đã dịch theo ngôn ngữ của luồng hiện tại, điền tham số vào `{0}`, `{1}`…:
/// `tr!("Đã mở {0} trong {1} s", name, secs)`. Định dạng số (`{:.2}`) làm trước khi truyền.
#[macro_export]
macro_rules! tr {
    ($key:literal $(,)?) => {
        $crate::i18n::t($key).to_string()
    };
    ($key:literal, $($arg:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::t($key), &[$(&$arg as &dyn ::std::fmt::Display),+])
    };
}

#[cfg(test)]
mod tests;
