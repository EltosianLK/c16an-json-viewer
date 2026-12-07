//! Sinh dữ liệu JSON hợp lệ, tất định (không ngẫu nhiên) để test & benchmark.
//!
//! - `wide`  : một mảng gốc rất rộng (hàng chục triệu phần tử nhỏ / GB).
//! - `deep`  : một chuỗi lồng `depth` cấp + danh sách bản ghi lồng vừa.
//! - `mixed` : object gốc gồm meta, một chuỗi đơn rất lớn, chuỗi lồng sâu và mảng rộng.
//!
//! Mọi hình dạng đều chứa chuỗi có `\"`, `\\`, `{`, `]`, `,` và tiếng Việt có dấu.

use std::io::{self, Write};

/// Hình dạng dữ liệu sinh ra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Shape {
    /// Mảng gốc rất rộng.
    Wide,
    /// Lồng rất sâu.
    Deep,
    /// Kết hợp: chuỗi lớn + lồng sâu + mảng rộng.
    Mixed,
}

/// Tham số sinh dữ liệu.
#[derive(Debug, Clone)]
pub struct GenOptions {
    /// Kích thước mục tiêu (byte); file sinh ra lớn hơn hoặc bằng một chút.
    pub size_bytes: u64,
    /// Hình dạng.
    pub shape: Shape,
    /// Số cấp lồng của chuỗi sâu (`deep`, `mixed`).
    pub depth: usize,
    /// Độ dài chuỗi đơn lớn (`mixed`).
    pub big_string_bytes: u64,
}

/// Số cấp lồng của mỗi bản ghi trong hình dạng `deep`.
const RECORD_NEST: usize = 8;
/// Mẫu lặp của chuỗi lớn (đã escape JSON).
const BIG_PATTERN: &str = r#"Tiếng Việt \"trích dẫn\" \\ {x} [y], "#;

/// Bộ ghi đếm byte.
struct Out<W: Write> {
    w: W,
    n: u64,
}

impl<W: Write> Out<W> {
    fn s(&mut self, s: &str) -> io::Result<()> {
        self.n += s.len() as u64;
        self.w.write_all(s.as_bytes())
    }

    fn fmt(&mut self, args: std::fmt::Arguments<'_>) -> io::Result<()> {
        let s = args.to_string();
        self.s(&s)
    }
}

/// Sinh dữ liệu vào `w`, trả số byte đã ghi.
pub fn generate<W: Write>(w: W, opts: &GenOptions) -> io::Result<u64> {
    let mut out = Out { w, n: 0 };
    match opts.shape {
        Shape::Wide => fill_array(&mut out, opts.size_bytes, wide_element)?,
        Shape::Deep => gen_deep(&mut out, opts)?,
        Shape::Mixed => gen_mixed(&mut out, opts)?,
    }
    out.s("\n")?;
    out.w.flush()?;
    Ok(out.n)
}

fn gen_deep<W: Write>(out: &mut Out<W>, opts: &GenOptions) -> io::Result<()> {
    out.s(r#"{"deep":"#)?;
    deep_chain(out, opts.depth)?;
    out.s(r#","items":"#)?;
    fill_array(out, opts.size_bytes.saturating_sub(1), nested_record)?;
    out.s("}")
}

fn gen_mixed<W: Write>(out: &mut Out<W>, opts: &GenOptions) -> io::Result<()> {
    out.s(r#"{"meta":{"generator":"jv-cli gen","shape":"mixed","ghi_chú":"Dữ liệu thử nghiệm"},"big_text":""#)?;
    big_string_body(out, opts.big_string_bytes)?;
    out.s(r#"","deep":"#)?;
    deep_chain(out, opts.depth)?;
    out.s(r#","data":"#)?;
    fill_array(out, opts.size_bytes.saturating_sub(1), wide_element)?;
    out.s("}")
}

/// Ghi `[e0,e1,…]` cho tới khi tổng số byte đạt `target`.
fn fill_array<W: Write>(
    out: &mut Out<W>,
    target: u64,
    element: fn(&mut Out<W>, u64) -> io::Result<()>,
) -> io::Result<()> {
    out.s("[")?;
    let mut i = 0u64;
    while out.n + 1 < target {
        if i > 0 {
            out.s(",")?;
        }
        element(out, i)?;
        i += 1;
    }
    out.s("]")
}

/// Phần tử nhỏ đa dạng; 1/4 là container.
fn wide_element<W: Write>(out: &mut Out<W>, i: u64) -> io::Result<()> {
    match i % 8 {
        0 | 4 => out.fmt(format_args!("{i}")),
        1 => out.fmt(format_args!("{}.{:02}", pseudo(i) % 10_000, i % 100)),
        2 => out.s(r#""v\"{]\\,""#),
        3 => out.s(r#""Việt Nam""#),
        5 => out.s(if i % 16 == 5 { "true" } else { "null" }),
        6 => out.fmt(format_args!(r#"{{"k":{i},"vn":"Hà Nội"}}"#)),
        _ => out.fmt(format_args!("[{i},null,false]")),
    }
}

/// Bản ghi lồng `RECORD_NEST` cấp.
fn nested_record<W: Write>(out: &mut Out<W>, i: u64) -> io::Result<()> {
    for _ in 0..RECORD_NEST {
        out.fmt(format_args!(r#"{{"id":{i},"child":"#))?;
    }
    out.fmt(format_args!(
        r#"{{"id":{i},"name":"Nguyễn Văn {i}","note":"có \"ngoặc\" {{ ] , \\ ","score":{}.{:02},"active":{},"tags":["a","b"],"addr":{{"city":"Hà Nội","zip":null}}}}"#,
        pseudo(i) % 1000,
        i % 100,
        i.is_multiple_of(2)
    ))?;
    out.s(&"}".repeat(RECORD_NEST))
}

/// Chuỗi lồng `depth` cấp, xen kẽ `{"d":` và `[`, không đệ quy.
fn deep_chain<W: Write>(out: &mut Out<W>, depth: usize) -> io::Result<()> {
    for level in 0..depth {
        out.s(if level.is_multiple_of(2) {
            r#"{"d":"#
        } else {
            "["
        })?;
    }
    out.s(r#""đáy""#)?;
    for level in (0..depth).rev() {
        out.s(if level.is_multiple_of(2) { "}" } else { "]" })?;
    }
    Ok(())
}

/// Thân chuỗi lớn (không gồm dấu `"`), độ dài ≥ `len` byte.
fn big_string_body<W: Write>(out: &mut Out<W>, len: u64) -> io::Result<()> {
    let chunk = BIG_PATTERN.repeat((64 << 10) / BIG_PATTERN.len());
    let mut written = 0u64;
    while written < len {
        out.s(&chunk)?;
        written += chunk.len() as u64;
    }
    Ok(())
}

/// Số giả ngẫu nhiên tất định (Knuth multiplicative hash).
fn pseudo(i: u64) -> u64 {
    i.wrapping_mul(2_654_435_761) >> 7
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn gen(shape: Shape) -> Vec<u8> {
        let opts = GenOptions {
            size_bytes: 300_000,
            shape,
            depth: 60,
            big_string_bytes: 100_000,
        };
        let mut buf = Vec::new();
        let n = generate(&mut buf, &opts).unwrap();
        assert_eq!(n, buf.len() as u64);
        assert!(
            n >= opts.size_bytes && n < opts.size_bytes + 70_000,
            "{shape:?}: {n}"
        );
        buf
    }

    /// (số container, độ sâu tối đa) — duyệt lặp bằng stack.
    fn stats(v: &Value) -> (usize, usize) {
        let (mut count, mut max_depth) = (0, 0);
        let mut stack = vec![(v, 0usize)];
        while let Some((v, d)) = stack.pop() {
            let children: Vec<&Value> = match v {
                Value::Array(a) => a.iter().collect(),
                Value::Object(o) => o.values().collect(),
                _ => continue,
            };
            count += 1;
            max_depth = max_depth.max(d + 1);
            stack.extend(children.into_iter().map(|c| (c, d + 1)));
        }
        (count, max_depth)
    }

    #[test]
    fn every_shape_is_valid_json_and_matches_index() {
        for shape in [Shape::Wide, Shape::Deep, Shape::Mixed] {
            let buf = gen(shape);
            let value: Value =
                serde_json::from_slice(&buf).unwrap_or_else(|e| panic!("{shape:?}: {e}"));
            let idx = jv_core::StructuralIndex::build(&buf, &|_| {}, &Default::default()).unwrap();
            let (count, depth) = stats(&value);
            assert_eq!(idx.container_count(), count, "{shape:?}");
            if shape != Shape::Wide {
                assert!(depth > 60, "{shape:?}: depth {depth}");
            }
        }
    }

    #[test]
    fn mixed_contains_big_string_and_tricky_chars() {
        let buf = gen(Shape::Mixed);
        let value: Value = serde_json::from_slice(&buf).unwrap();
        let big = value["big_text"].as_str().unwrap();
        assert!(big.len() >= 100_000);
        assert!(big.contains("Tiếng Việt \"trích dẫn\" \\ {x} [y], "));
    }

    #[test]
    fn deterministic_output() {
        assert_eq!(gen(Shape::Wide), gen(Shape::Wide));
    }
}
