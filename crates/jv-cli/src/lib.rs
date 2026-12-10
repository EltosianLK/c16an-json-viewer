//! Lệnh dòng lệnh: lập chỉ mục, lấy giá trị theo đường dẫn, kiểm tra cấu trúc,
//! thu gọn / định dạng đẹp, tìm tất cả, xuất CSV, thống kê trường, nén zip, sinh dữ liệu test.
//!
//! Dùng chung cho binary `jv-cli` và chế độ dòng lệnh của `c16an-json-viewer`.

mod gen;
mod tools;

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use anyhow::Context;
use clap::{Parser, Subcommand};
use jv_core::format::Style;
use jv_core::preview::{group_digits as group, human_size as human};
use jv_core::search::{Hit, Query, FIND_ALL_LIMIT};
use jv_core::stats;
use jv_core::table::{self, Table};
use jv_core::{path, Config, FileSource, Navigator, StructuralIndex};

use gen::{GenOptions, Shape};

pub(crate) const MIB: u64 = 1 << 20;
/// Chuỗi đơn lớn nhất trong hình dạng `mixed` (byte).
const BIG_STRING_MAX: u64 = 100 * MIB;

#[derive(Parser)]
#[command(version, about = "c16an JSON Viewer — dòng lệnh cho file JSON lớn")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Lập chỉ mục file và in thống kê (kích thước, số container, MB/s, RAM index).
    Index {
        /// File JSON.
        file: PathBuf,
    },
    /// In giá trị raw theo đường dẫn, ví dụ `$.a.b[3]['x y']`.
    Get {
        /// File JSON.
        file: PathBuf,
        /// Đường dẫn bắt đầu bằng `$`.
        path: String,
        /// In thời gian lập chỉ mục / tra cứu ra stderr.
        #[arg(short, long)]
        verbose: bool,
    },
    /// Kiểm tra cấu trúc JSON chặt chẽ (RFC 8259); sai thì in dòng/cột và chỉ chỗ lỗi.
    Check {
        /// File JSON.
        file: PathBuf,
    },
    /// Thu gọn JSON (bỏ mọi khoảng trắng thừa). Không có `-o` thì in ra stdout.
    Compact {
        /// File JSON.
        file: PathBuf,
        /// File đầu ra.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Định dạng đẹp JSON (mỗi phần tử một dòng, thụt lề). Không có `-o` thì in ra stdout.
    Pretty {
        /// File JSON.
        file: PathBuf,
        /// File đầu ra.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Số dấu cách mỗi cấp thụt lề.
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u8).range(0..=16))]
        indent: u8,
        /// Thụt lề bằng tab thay cho dấu cách.
        #[arg(long)]
        tab: bool,
    },
    /// Liệt kê mọi nút khớp (dòng, đường dẫn, xem trước), mỗi kết quả một dòng TSV.
    /// Mặc định phân biệt hoa thường và dấu như `grep`; `-i` bỏ hoa thường, `-a` bỏ dấu.
    /// Gõ `'"abc"'` (có ngoặc kép) để chỉ khớp khoá / giá trị đúng bằng `abc`.
    Find {
        /// File JSON.
        file: PathBuf,
        /// Chuỗi cần tìm (phân biệt hoa thường).
        query: String,
        /// Số kết quả tối đa.
        #[arg(long, default_value_t = FIND_ALL_LIMIT)]
        limit: usize,
        /// Không phân biệt hoa thường (`hà nội` khớp cả `HÀ NỘI`).
        #[arg(short, long)]
        ignore_case: bool,
        /// Bỏ dấu tiếng Việt (`ha noi` khớp `Hà Nội`, NFC lẫn NFD; `d` khớp `đ`).
        #[arg(short = 'a', long)]
        ignore_accents: bool,
    },
    /// Xuất một mảng thành CSV (mỗi phần tử một dòng; UTF-8 có BOM, mở thẳng bằng Excel).
    /// Cột lấy từ 1.000 phần tử đầu; object lồng thành cột `addr.city`.
    Csv {
        /// File JSON.
        file: PathBuf,
        /// Đường dẫn tới mảng (mặc định `$`: gốc).
        #[arg(default_value = "$")]
        path: String,
        /// File CSV đầu ra (mặc định cạnh file gốc, đổi đuôi thành .csv).
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Thống kê từng trường của một mảng (có mặt, thiếu, null, kiểu, min/max, giá trị phổ biến),
    /// in TSV ra stdout (dán thẳng vào Excel). Quét toàn bộ mảng.
    Stats {
        /// File JSON.
        file: PathBuf,
        /// Đường dẫn tới mảng (mặc định `$`: gốc).
        #[arg(default_value = "$")]
        path: String,
    },
    /// Nén file thành .zip (Deflate mức 9, giữ tên file): `a.json` → `a.zip`.
    Zip {
        /// File cần nén.
        file: PathBuf,
        /// File .zip đầu ra (mặc định cạnh file gốc, đổi đuôi .json thành .zip).
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Sinh file JSON test.
    Gen {
        /// File đầu ra.
        out: PathBuf,
        /// Kích thước mục tiêu (MiB).
        #[arg(long)]
        size_mb: u64,
        /// Hình dạng dữ liệu.
        #[arg(long, value_enum, default_value_t = Shape::Mixed)]
        shape: Shape,
        /// Số cấp lồng của chuỗi sâu (deep, mixed).
        #[arg(long, default_value_t = 100_000)]
        depth: usize,
    },
}

/// Tham số đầu tiên là lệnh CLI (hoặc cờ trợ giúp/phiên bản) chứ không phải đường dẫn file.
/// Dùng để `c16an-json-viewer` chọn chế độ: có lệnh → CLI, còn lại → giao diện.
pub fn is_cli_invocation(first_arg: &OsStr) -> bool {
    const ARGS: [&str; 15] = [
        "index",
        "get",
        "check",
        "compact",
        "pretty",
        "zip",
        "find",
        "csv",
        "stats",
        "gen",
        "help",
        "-h",
        "--help",
        "-V",
        "--version",
    ];
    ARGS.iter().any(|a| first_arg == OsStr::new(a))
}

/// Chạy CLI với `args` (phần tử đầu là tên chương trình, như `std::env::args_os`).
/// Tên chương trình hiện trong phần trợ giúp lấy từ `args[0]`.
pub fn run(args: impl IntoIterator<Item = OsString>) -> ExitCode {
    let result = match Cli::parse_from(args).cmd {
        Cmd::Index { file } => cmd_index(&file),
        Cmd::Get {
            file,
            path,
            verbose,
        } => cmd_get(&file, &path, verbose),
        Cmd::Check { file } => tools::cmd_check(&file),
        Cmd::Compact { file, out } => tools::cmd_format(&file, out.as_deref(), Style::Compact),
        Cmd::Pretty {
            file,
            out,
            indent,
            tab,
        } => {
            let style = Style::Pretty(tools::indent(indent, tab));
            tools::cmd_format(&file, out.as_deref(), style)
        }
        Cmd::Zip { file, out } => tools::cmd_zip(&file, out.as_deref()),
        Cmd::Find {
            file,
            query,
            limit,
            ignore_case,
            ignore_accents,
        } => {
            let query = Query::parse(&query)
                .ignore_case(ignore_case)
                .ignore_accents(ignore_accents);
            cmd_find(&file, query, limit)
        }
        Cmd::Csv { file, path, out } => cmd_csv(&file, &path, out.as_deref()),
        Cmd::Stats { file, path } => cmd_stats(&file, &path),
        Cmd::Gen {
            out,
            size_mb,
            shape,
            depth,
        } => cmd_gen(&out, size_mb, shape, depth),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Lỗi: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Chạy `work(progress)`; nếu stderr là terminal thì in "`label` NN%" tại chỗ.
/// Trả kết quả kèm số giây đã chạy.
pub(crate) fn with_progress<T>(
    label: &str,
    len: u64,
    work: impl FnOnce(&dyn Fn(u64)) -> T,
) -> (T, f64) {
    let tty = std::io::stderr().is_terminal();
    let progress = |pos: u64| {
        if tty {
            eprint!("\r{label} {:>3}%", pos * 100 / len.max(1));
        }
    };
    let started = Instant::now();
    let result = work(&progress);
    let secs = started.elapsed().as_secs_f64();
    if tty {
        eprint!("\r\x1b[2K");
    }
    (result, secs)
}

/// Mở file + lập chỉ mục, in tiến độ ra stderr. Trả kèm số giây lập chỉ mục.
/// Lỗi dữ liệu được giải thích kèm dòng/cột như lệnh `check`.
fn open_and_index(path: &Path) -> anyhow::Result<(FileSource, StructuralIndex, f64)> {
    let src = FileSource::open(path)?;
    let (built, secs) = with_progress("Đang lập chỉ mục", src.len(), |p| {
        StructuralIndex::build(src.bytes(), p, &AtomicBool::new(false))
    });
    let idx = built
        .map_err(|e| tools::explain(e, src.bytes()))
        .with_context(|| format!("lập chỉ mục {} thất bại", path.display()))?;
    Ok((src, idx, secs))
}

fn cmd_index(path: &Path) -> anyhow::Result<()> {
    let (src, idx, secs) = open_and_index(path)?;
    let len = src.len();
    println!("File:        {}", path.display());
    println!("Kích thước:  {} ({} byte)", human(len), group(len));
    println!("Gốc:         {:?}", idx.root().kind);
    println!("Container:   {}", group(idx.container_count() as u64));
    println!("Thời gian:   {secs:.3} s");
    println!(
        "Tốc độ:      {:.1} MiB/s",
        len as f64 / MIB as f64 / secs.max(1e-9)
    );
    println!(
        "RAM index:   {} ({} byte/container)",
        human(idx.memory_bytes() as u64),
        std::mem::size_of::<jv_core::Container>()
    );
    Ok(())
}

fn cmd_get(file: &Path, path: &str, verbose: bool) -> anyhow::Result<()> {
    let segments = path::parse_path(path)?;
    let (src, idx, index_secs) = open_and_index(file)?;
    let nav = Navigator::new(Arc::new(src), Arc::new(idx), Config::default().page);
    let started = Instant::now();
    let entry = path::resolve(&nav, &segments)?;
    let lookup_secs = started.elapsed().as_secs_f64();
    let value = &nav.bytes()[entry.value.start as usize..entry.value.end as usize];
    let mut out = std::io::stdout().lock();
    out.write_all(value)?;
    out.write_all(b"\n")?;
    if verbose {
        eprintln!(
            "{:?} · {} · offset {} · index {index_secs:.3} s · tra cứu {lookup_secs:.3} s",
            entry.kind,
            human(entry.value.len()),
            entry.value.start
        );
    }
    Ok(())
}

fn cmd_csv(file: &Path, path: &str, out: Option<&Path>) -> anyhow::Result<()> {
    let out = out.map_or_else(|| table::csv_path(file), Path::to_path_buf);
    jv_core::output::ensure_distinct(file, &out)?;
    let segments = path::parse_path(path)?;
    let (src, idx, _) = open_and_index(file)?;
    let nav = Navigator::new(Arc::new(src), Arc::new(idx), Config::default().page);
    let table = Table::new(&nav, &path::resolve(&nav, &segments)?)?;
    let cancel = AtomicBool::new(false);
    let (rows, secs) = with_progress("Đang xuất CSV", table.byte_len(), |p| {
        table::csv_to_file(&nav, &table, &out, p, &cancel)
    });
    println!(
        "Đã xuất {} · {} dòng × {} cột · {secs:.2} s",
        out.display(),
        group(rows?),
        table.columns().len()
    );
    for w in table::warnings(&table) {
        eprintln!("Lưu ý: {w}");
    }
    Ok(())
}

fn cmd_stats(file: &Path, path: &str) -> anyhow::Result<()> {
    let segments = path::parse_path(path)?;
    let (src, idx, _) = open_and_index(file)?;
    let nav = Navigator::new(Arc::new(src), Arc::new(idx), Config::default().page);
    let entry = path::resolve(&nav, &segments)?;
    let cancel = AtomicBool::new(false);
    let (profile, secs) = with_progress("Đang thống kê", entry.value.len(), |p| {
        stats::profile(&nav, &entry, p, &cancel)
    });
    let profile = profile?;
    std::io::stdout()
        .lock()
        .write_all(profile.to_tsv().as_bytes())?;
    eprintln!(
        "{} phần tử · {} trường · {secs:.2} s",
        group(profile.rows),
        profile.fields.len()
    );
    Ok(())
}

fn cmd_find(file: &Path, query: Query, limit: usize) -> anyhow::Result<()> {
    let (src, idx, _) = open_and_index(file)?;
    let len = src.len();
    let nav = Navigator::new(Arc::new(src), Arc::new(idx), Config::default().page);
    let mut out = BufWriter::new(std::io::stdout().lock());
    // Không ghi được (ví dụ `| head` đã đóng ống) → dừng quét thay vì đọc hết file.
    let stop = AtomicBool::new(false);
    let mut written = Ok(());
    let mut on_hit = |h: Hit| {
        if written.is_ok() {
            written = writeln!(out, "{}", h.tsv_row());
            stop.store(written.is_err(), Ordering::Relaxed);
        }
    };
    let (found, secs) = with_progress("Đang tìm", len, |p| {
        query.find_all(&nav, limit, p, &stop, &mut on_hit)
    });
    written?;
    out.flush()?;
    let found = found?;
    let more = if found.truncated {
        format!(" (dừng ở giới hạn {}, còn nữa)", group(limit as u64))
    } else {
        String::new()
    };
    eprintln!("{} kết quả{more} · {secs:.2} s", group(found.hits as u64));
    Ok(())
}

fn cmd_gen(out: &Path, size_mb: u64, shape: Shape, depth: usize) -> anyhow::Result<()> {
    let size_bytes = size_mb * MIB;
    let opts = GenOptions {
        size_bytes,
        shape,
        depth,
        big_string_bytes: (size_bytes / 2).min(BIG_STRING_MAX),
    };
    let file = File::create(out).with_context(|| format!("không tạo được {}", out.display()))?;
    let started = Instant::now();
    let mut w = BufWriter::with_capacity(4 * MIB as usize, file);
    let n = gen::generate(&mut w, &opts)?;
    w.flush()?;
    println!(
        "Đã sinh {} ({:?}, depth {depth}) vào {} trong {:.1} s",
        human(n),
        shape,
        out.display(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_invocation_is_detected_only_for_commands() {
        for a in [
            "index", "get", "check", "compact", "pretty", "find", "csv", "stats", "gen", "--help",
            "-V",
        ] {
            assert!(is_cli_invocation(OsStr::new(a)), "{a}");
        }
        for a in ["data.json", "D:\\du lieu\\get.json", "", "INDEX"] {
            assert!(!is_cli_invocation(OsStr::new(a)), "{a}");
        }
    }
}
