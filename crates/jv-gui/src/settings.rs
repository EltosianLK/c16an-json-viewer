//! Cấu hình người dùng giữ giữa các lần mở: hiện chỉ có ngôn ngữ giao diện, lưu dạng
//! `lang=en` trong `%APPDATA%\c16an-json-viewer\settings.txt` (Windows) hoặc
//! `$XDG_CONFIG_HOME/c16an-json-viewer/settings.txt` (mặc định `~/.config/…`).

use std::path::{Path, PathBuf};

use jv_core::i18n::Lang;

/// Thư mục cấu hình của ứng dụng.
const DIR: &str = "c16an-json-viewer";
/// Tên file cấu hình.
const FILE: &str = "settings.txt";

/// Đường dẫn file cấu hình của người dùng hiện tại (`None` nếu không xác định được).
pub fn default_path() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    let base = if cfg!(windows) {
        var("APPDATA").map(PathBuf::from)
    } else {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join(DIR).join(FILE))
}

/// Ngôn ngữ đã lưu; file chưa có, hỏng hay mã lạ thì `None` (dùng mặc định).
pub fn load_lang(path: &Path) -> Option<Lang> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("lang="))
        .find_map(Lang::from_code)
}

/// Lưu ngôn ngữ (tạo thư mục nếu chưa có).
pub fn save_lang(path: &Path, lang: Lang) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, format!("lang={}\n", lang.code()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_round_trips_and_bad_files_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join(FILE);
        assert_eq!(load_lang(&path), None, "chưa có file");
        save_lang(&path, Lang::Ko).unwrap();
        assert_eq!(load_lang(&path), Some(Lang::Ko));
        std::fs::write(&path, "# x\nlang=fr\n").unwrap();
        assert_eq!(load_lang(&path), None, "mã lạ");
        std::fs::write(&path, "\u{FEFF}theme=dark\r\n lang=zh \r\n").unwrap();
        assert_eq!(load_lang(&path), Some(Lang::Zh));
    }
}
