//! Kiểm tra JSON chặt chẽ theo RFC 8259 và ghi lại ở dạng thu gọn (compact) hoặc
//! định dạng đẹp (pretty print).
//!
//! Một lượt, không đệ quy (ngăn xếp tường minh), bộ nhớ chỉ tỉ lệ với độ sâu lồng:
//! chạy được với file hàng chục GB ánh xạ bằng mmap. Kiểm tra và định dạng dùng chung
//! một bộ duyệt [`Walker`]; chỉ khác nhau ở [`Emit`] nhận token (DRY).

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::error::{JvError, Result};
use crate::progress::Ticker;
use crate::scan::{is_ws, skip_ws};
use crate::token;
use crate::Config;

/// Bộ đệm ghi file đầu ra.
const OUT_BUFFER: usize = 4 << 20;

/// Kiểu thụt lề khi định dạng đẹp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indent {
    /// `n` dấu cách mỗi cấp.
    Spaces(u8),
    /// Một ký tự tab mỗi cấp.
    Tab,
}

/// Kiểu đầu ra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Bỏ mọi khoảng trắng thừa, một dòng.
    Compact,
    /// Mỗi phần tử một dòng, thụt lề theo cấp; kết thúc bằng xuống dòng.
    Pretty(Indent),
}

/// Thống kê sau một lượt duyệt hợp lệ.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Summary {
    /// Số giá trị (gồm cả object/array, không tính tên khoá).
    pub values: u64,
    /// Độ sâu lồng lớn nhất (giá trị vô hướng ở gốc = 0).
    pub max_depth: usize,
}

/// Kiểm tra `bytes` là đúng một văn bản JSON hợp lệ. Dừng ở lỗi đầu tiên
/// (Fail Fast) với offset chính xác. `progress`/`cancel` như khi lập chỉ mục.
pub fn validate(bytes: &[u8], progress: &dyn Fn(u64), cancel: &AtomicBool) -> Result<Summary> {
    Walker::new(bytes, Discard, ticker(progress, cancel)).run()
}

/// Kiểm tra và đồng thời ghi `bytes` ra `out` theo `style`.
/// Gặp lỗi thì dừng; phần đã ghi ra `out` khi đó là dở dang.
pub fn write_formatted(
    bytes: &[u8],
    style: Style,
    out: impl Write,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Summary> {
    match style {
        Style::Compact => Walker::new(bytes, Compact(out), ticker(progress, cancel)).run(),
        Style::Pretty(indent) => {
            Walker::new(bytes, Pretty::new(out, indent), ticker(progress, cancel)).run()
        }
    }
}

/// Ghi kết quả ra file `out` một cách an toàn: ghi vào `<out>.part` rồi đổi tên khi
/// thành công; lỗi hoặc huỷ thì xoá file tạm, `out` cũ (nếu có) giữ nguyên.
pub fn format_to_file(
    bytes: &[u8],
    style: Style,
    out: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Summary> {
    let part = part_path(out);
    let result = write_part(bytes, style, &part, progress, cancel).and_then(|summary| {
        fs::rename(&part, out).map_err(|e| io_error(out, e))?;
        Ok(summary)
    });
    if result.is_err() {
        // Dọn file tạm; nếu không xoá được thì lỗi gốc vẫn quan trọng hơn.
        let _ = fs::remove_file(&part);
    }
    result
}

/// Từ chối ghi đè lên chính file đang đọc (file đầu vào được ánh xạ bằng mmap).
pub fn ensure_distinct(input: &Path, output: &Path) -> Result<()> {
    match (fs::canonicalize(input), fs::canonicalize(output)) {
        (Ok(a), Ok(b)) if a == b => Err(JvError::SameFile { path: b }),
        _ => Ok(()),
    }
}

/// Báo tiến độ theo chu kỳ mặc định của [`Config`].
fn ticker<'a>(progress: &'a dyn Fn(u64), cancel: &'a AtomicBool) -> Ticker<'a> {
    Ticker::new(0, Config::default().progress_interval, progress, cancel)
}

/// `<out>.part`.
fn part_path(out: &Path) -> PathBuf {
    let mut name = out.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

fn io_error(path: &Path, source: io::Error) -> JvError {
    JvError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn write_part(
    bytes: &[u8],
    style: Style,
    part: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Summary> {
    let file = File::create(part).map_err(|e| io_error(part, e))?;
    let mut w = BufWriter::with_capacity(OUT_BUFFER, file);
    let summary = write_formatted(bytes, style, &mut w, progress, cancel)?;
    w.flush().map_err(|e| io_error(part, e))?;
    Ok(summary)
}

// ---------------------------------------------------------------- đầu ra

/// Nơi nhận token đã kiểm tra. Container rỗng đến dưới dạng `atom(b"{}")`.
trait Emit {
    fn open(&mut self, c: u8) -> io::Result<()>;
    fn close(&mut self, c: u8) -> io::Result<()>;
    fn comma(&mut self) -> io::Result<()>;
    fn colon(&mut self) -> io::Result<()>;
    fn atom(&mut self, raw: &[u8]) -> io::Result<()>;
    fn finish(&mut self) -> io::Result<()>;
}

/// Chỉ kiểm tra, không ghi gì.
struct Discard;

impl Emit for Discard {
    fn open(&mut self, _: u8) -> io::Result<()> {
        Ok(())
    }
    fn close(&mut self, _: u8) -> io::Result<()> {
        Ok(())
    }
    fn comma(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn colon(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn atom(&mut self, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
    fn finish(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Ghi liền, không khoảng trắng.
struct Compact<W>(W);

impl<W: Write> Emit for Compact<W> {
    fn open(&mut self, c: u8) -> io::Result<()> {
        self.0.write_all(&[c])
    }
    fn close(&mut self, c: u8) -> io::Result<()> {
        self.0.write_all(&[c])
    }
    fn comma(&mut self) -> io::Result<()> {
        self.0.write_all(b",")
    }
    fn colon(&mut self) -> io::Result<()> {
        self.0.write_all(b":")
    }
    fn atom(&mut self, raw: &[u8]) -> io::Result<()> {
        self.0.write_all(raw)
    }
    fn finish(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Mỗi phần tử một dòng, thụt lề `unit` mỗi cấp.
struct Pretty<W> {
    out: W,
    unit: &'static [u8],
    depth: usize,
}

impl<W: Write> Pretty<W> {
    fn new(out: W, indent: Indent) -> Self {
        const SPACES: &[u8] = b"                ";
        let unit = match indent {
            Indent::Spaces(n) => &SPACES[..usize::from(n).min(SPACES.len())],
            Indent::Tab => b"\t",
        };
        Self {
            out,
            unit,
            depth: 0,
        }
    }

    fn newline(&mut self) -> io::Result<()> {
        self.out.write_all(b"\n")?;
        for _ in 0..self.depth {
            self.out.write_all(self.unit)?;
        }
        Ok(())
    }
}

impl<W: Write> Emit for Pretty<W> {
    fn open(&mut self, c: u8) -> io::Result<()> {
        self.out.write_all(&[c])?;
        self.depth += 1;
        self.newline()
    }
    fn close(&mut self, c: u8) -> io::Result<()> {
        self.depth = self.depth.saturating_sub(1);
        self.newline()?;
        self.out.write_all(&[c])
    }
    fn comma(&mut self) -> io::Result<()> {
        self.out.write_all(b",")?;
        self.newline()
    }
    fn colon(&mut self) -> io::Result<()> {
        self.out.write_all(b": ")
    }
    fn atom(&mut self, raw: &[u8]) -> io::Result<()> {
        self.out.write_all(raw)
    }
    fn finish(&mut self) -> io::Result<()> {
        self.out.write_all(b"\n")
    }
}

// ---------------------------------------------------------------- bộ duyệt

/// Thứ được chờ tại vị trí kế tiếp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// Một giá trị (gốc, sau `:`, sau `[` hoặc `,` trong mảng).
    Value,
    /// Tên khoá (sau `{` hoặc `,` trong object).
    Key,
    /// Dấu `:` sau tên khoá.
    Colon,
    /// `,` hoặc dấu đóng sau một giá trị (hoặc hết file ở gốc).
    Next,
}

/// Máy trạng thái duyệt toàn bộ văn bản. `stack` giữ (dấu mở, offset) của các
/// container đang mở — thay cho đệ quy, nên lồng 100 000 cấp vẫn an toàn.
struct Walker<'a, E> {
    b: &'a [u8],
    emit: E,
    ticker: Ticker<'a>,
    stack: Vec<(u8, usize)>,
    summary: Summary,
}

/// Bọc lỗi ghi đầu ra.
fn out(r: io::Result<()>) -> Result<()> {
    r.map_err(|source| JvError::Output { source })
}

impl<'a, E: Emit> Walker<'a, E> {
    fn new(b: &'a [u8], emit: E, ticker: Ticker<'a>) -> Self {
        Self {
            b,
            emit,
            ticker,
            stack: Vec::new(),
            summary: Summary::default(),
        }
    }

    fn run(mut self) -> Result<Summary> {
        let mut pos = skip_ws(self.b, 0);
        if pos >= self.b.len() {
            return Err(JvError::NoRootValue);
        }
        let mut expect = Expect::Value;
        loop {
            self.ticker.tick(pos)?;
            // Đường tắt: đa số token không có khoảng trắng phía trước.
            if self.b.get(pos).is_some_and(|&c| is_ws(c)) {
                pos = skip_ws(self.b, pos);
            }
            let Some(&c) = self.b.get(pos) else { break };
            (pos, expect) = match expect {
                Expect::Value => self.value(pos, c)?,
                Expect::Key => self.key(pos, c)?,
                Expect::Colon => self.colon(pos, c)?,
                Expect::Next => self.next(pos, c)?,
            };
        }
        if let Some(&(_, open)) = self.stack.last() {
            return Err(JvError::Unclosed {
                offset: open as u64,
            });
        }
        out(self.emit.finish())?;
        self.ticker.finish(self.b.len());
        Ok(self.summary)
    }

    fn value(&mut self, pos: usize, c: u8) -> Result<(usize, Expect)> {
        let end = match c {
            b'{' | b'[' => return self.open(pos, c),
            b'"' => token::string(self.b, pos)?,
            b'-' | b'0'..=b'9' => token::number(self.b, pos)?,
            b't' | b'f' | b'n' => token::literal(self.b, pos)?,
            b']' if self.stack.last().is_some_and(|&(o, _)| o == b'[') => {
                return Err(token::invalid(pos, "dấu phẩy thừa trước ']'"))
            }
            b'}' | b']' if self.stack.is_empty() => {
                return Err(JvError::UnexpectedClose { offset: pos as u64 })
            }
            _ => return Err(token::unexpected_value(pos, c)),
        };
        out(self.emit.atom(&self.b[pos..end]))?;
        self.summary.values += 1;
        Ok((end, Expect::Next))
    }

    fn open(&mut self, pos: usize, c: u8) -> Result<(usize, Expect)> {
        let (close, empty, expect) = if c == b'{' {
            (b'}', &b"{}"[..], Expect::Key)
        } else {
            (b']', &b"[]"[..], Expect::Value)
        };
        self.summary.values += 1;
        self.summary.max_depth = self.summary.max_depth.max(self.stack.len() + 1);
        let after = skip_ws(self.b, pos + 1);
        if self.b.get(after) == Some(&close) {
            out(self.emit.atom(empty))?;
            return Ok((after + 1, Expect::Next));
        }
        out(self.emit.open(c))?;
        self.stack.push((c, pos));
        Ok((pos + 1, expect))
    }

    fn key(&mut self, pos: usize, c: u8) -> Result<(usize, Expect)> {
        if c != b'"' {
            return Err(token::unexpected_key(pos, c));
        }
        let end = token::string(self.b, pos)?;
        out(self.emit.atom(&self.b[pos..end]))?;
        Ok((end, Expect::Colon))
    }

    fn colon(&mut self, pos: usize, c: u8) -> Result<(usize, Expect)> {
        if c != b':' {
            return Err(JvError::Syntax {
                offset: pos as u64,
                expected: "dấu hai chấm ':' sau tên khoá",
            });
        }
        out(self.emit.colon())?;
        Ok((pos + 1, Expect::Value))
    }

    fn next(&mut self, pos: usize, c: u8) -> Result<(usize, Expect)> {
        let offset = pos as u64;
        let Some(&(open, _)) = self.stack.last() else {
            return Err(match c {
                b'}' | b']' => JvError::UnexpectedClose { offset },
                _ => JvError::TrailingData { offset },
            });
        };
        let in_object = open == b'{';
        match c {
            b',' => {
                out(self.emit.comma())?;
                Ok((
                    pos + 1,
                    if in_object {
                        Expect::Key
                    } else {
                        Expect::Value
                    },
                ))
            }
            b'}' | b']' if in_object == (c == b'}') => {
                self.stack.pop();
                out(self.emit.close(c))?;
                Ok((pos + 1, Expect::Next))
            }
            b'}' | b']' => Err(JvError::MismatchedBracket { offset }),
            _ => Err(JvError::Syntax {
                offset,
                expected: if in_object {
                    "dấu phẩy ',' hoặc '}'"
                } else {
                    "dấu phẩy ',' hoặc ']'"
                },
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(s: &str) -> Result<Summary> {
        validate(s.as_bytes(), &|_| {}, &AtomicBool::new(false))
    }

    fn fmt(s: &str, style: Style) -> String {
        let mut out = Vec::new();
        write_formatted(
            s.as_bytes(),
            style,
            &mut out,
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap_or_else(|e| panic!("{s}: {e}"));
        String::from_utf8(out).unwrap()
    }

    /// (offset lỗi, thông báo) của văn bản sai.
    fn error(s: &str) -> (u64, String) {
        let e = check(s).expect_err(s);
        (e.offset().unwrap_or(u64::MAX), e.to_string())
    }

    #[test]
    fn valid_documents() {
        for s in [
            "0",
            " \"x\" ",
            "null",
            "{}",
            "[]",
            "[ ]",
            "{\n}",
            r#"{"a":[1,2,{"b":null}],"c":"d"}"#,
            "[[[[]]]]",
        ] {
            assert!(check(s).is_ok(), "{s}: {:?}", check(s));
        }
    }

    #[test]
    fn summary_counts_values_and_depth() {
        let s = check(r#"{"a":[1,2,{"b":null}],"c":{}}"#).unwrap();
        assert_eq!(s.values, 7); // gốc, mảng, 1, 2, {"b"}, null, {}
        assert_eq!(s.max_depth, 3);
        assert_eq!(check("5").unwrap().max_depth, 0);
    }

    #[test]
    fn errors_report_first_bad_byte() {
        let cases = [
            ("[1,,2]", 3, "giá trị JSON"),
            ("[1,2,]", 5, "dấu phẩy thừa"),
            (r#"{"a":1,}"#, 7, "dấu phẩy thừa"),
            (r#"{a:1}"#, 1, "ngoặc kép"),
            (r#"{'a':1}"#, 1, "nháy đơn"),
            (r#"{"a" 1}"#, 5, "hai chấm"),
            (r#"{"a":1 "b":2}"#, 7, "dấu phẩy"),
            ("[1 2]", 3, "dấu phẩy"),
            (r#"{"a":tru}"#, 5, "true, false, null"),
            ("[NaN]", 1, "NaN"),
            ("[01]", 1, "chữ số 0"),
            ("[1] // c", 4, "thừa"),
            ("[/* c */ 1]", 1, "chú thích"),
            ("[1}", 2, "không khớp"),
            ("]", 0, "dấu đóng thừa"),
            ("[1]]", 3, "dấu đóng thừa"),
            ("{\"a\":[1,2}", 9, "không khớp"),
            ("\"a\tb\"", 2, "ký tự điều khiển"),
        ];
        for (input, offset, needle) in cases {
            let (got, msg) = error(input);
            assert_eq!(got, offset, "{input}: {msg}");
            assert!(msg.contains(needle), "{input}: {msg}");
        }
    }

    #[test]
    fn unclosed_reports_innermost_open_bracket() {
        assert_eq!(error(r#"{"a":[1,2"#).0, 5);
        assert_eq!(error("[").0, 0);
        assert!(matches!(check("   "), Err(JvError::NoRootValue)));
        assert!(matches!(check(""), Err(JvError::NoRootValue)));
        assert!(matches!(
            check(r#"{"a":"x"#),
            Err(JvError::UnterminatedString { offset: 5 })
        ));
    }

    #[test]
    fn compact_removes_whitespace_only() {
        let src = "{ \"a b\" : [ 1 , 2.5e3 , \"x y\" ] ,\n \"c\" : { } , \"d\":[ ] }";
        assert_eq!(
            fmt(src, Style::Compact),
            r#"{"a b":[1,2.5e3,"x y"],"c":{},"d":[]}"#
        );
    }

    #[test]
    fn pretty_indents_each_level() {
        let src = r#"{"a":[1,{"b":null}],"c":{},"d":"x"}"#;
        let want = "{\n  \"a\": [\n    1,\n    {\n      \"b\": null\n    }\n  ],\n  \"c\": {},\n  \"d\": \"x\"\n}\n";
        assert_eq!(fmt(src, Style::Pretty(Indent::Spaces(2))), want);
        assert_eq!(fmt("[1]", Style::Pretty(Indent::Tab)), "[\n\t1\n]\n");
        assert_eq!(fmt("7", Style::Pretty(Indent::Spaces(4))), "7\n");
    }

    #[test]
    fn pretty_then_compact_round_trips() {
        let src = r#"{"k":[true,false,null,-0.5,"é\n",[[]],{"z":{}}]}"#;
        let pretty = fmt(src, Style::Pretty(Indent::Spaces(4)));
        assert_eq!(fmt(&pretty, Style::Compact), src);
    }

    #[test]
    fn deep_nesting_100k_without_stack_overflow() {
        let depth = 100_000;
        let s = "[".repeat(depth) + &"]".repeat(depth);
        let summary = check(&s).unwrap();
        assert_eq!(summary.max_depth, depth);
        assert_eq!(fmt(&s, Style::Compact), s);
    }

    #[test]
    fn cancel_stops_with_cancelled() {
        let s = format!("[{}0]", "0,".repeat(1 << 20));
        let cancel = AtomicBool::new(true);
        let ticker = Ticker::new(0, 1024, &|_| {}, &cancel);
        let result = Walker::new(s.as_bytes(), Discard, ticker).run();
        assert!(matches!(result, Err(JvError::Cancelled)));
    }

    #[test]
    fn format_to_file_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.json");
        let cancel = AtomicBool::new(false);
        format_to_file(b"[ 1 , 2 ]", Style::Compact, &out, &|_| {}, &cancel).unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), "[1,2]");
        // Lỗi giữa chừng: file cũ giữ nguyên, không để lại file tạm.
        let err = format_to_file(b"[1,,2]", Style::Compact, &out, &|_| {}, &cancel);
        assert!(err.is_err());
        assert_eq!(fs::read_to_string(&out).unwrap(), "[1,2]");
        assert!(!part_path(&out).exists());
    }

    #[test]
    fn same_input_and_output_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.json");
        fs::write(&f, "[]").unwrap();
        let alias = dir.path().join(".").join("a.json");
        assert!(matches!(
            ensure_distinct(&f, &alias),
            Err(JvError::SameFile { .. })
        ));
        assert!(ensure_distinct(&f, &dir.path().join("b.json")).is_ok());
    }
}
