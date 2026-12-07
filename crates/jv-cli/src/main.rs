//! `jv-cli` — lập chỉ mục, lấy giá trị theo đường dẫn, sinh dữ liệu test.

mod gen;

use std::fs::File;
use std::io::{BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Instant;

use anyhow::Context;
use clap::{Parser, Subcommand};
use jv_core::{path, Config, FileSource, Navigator, StructuralIndex};

use gen::{GenOptions, Shape};

const MIB: u64 = 1 << 20;
/// Chuỗi đơn lớn nhất trong hình dạng `mixed` (byte).
const BIG_STRING_MAX: u64 = 100 * MIB;

#[derive(Parser)]
#[command(name = "jv-cli", version, about = "CLI cho JSON viewer file lớn")]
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

fn main() -> ExitCode {
    let result = match Cli::parse().cmd {
        Cmd::Index { file } => cmd_index(&file),
        Cmd::Get {
            file,
            path,
            verbose,
        } => cmd_get(&file, &path, verbose),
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

/// Mở file + lập chỉ mục, in tiến độ ra stderr. Trả kèm số giây lập chỉ mục.
fn open_and_index(path: &Path) -> anyhow::Result<(FileSource, StructuralIndex, f64)> {
    let src = FileSource::open(path)?;
    let len = src.len();
    let tty = std::io::stderr().is_terminal();
    let started = Instant::now();
    let progress = |pos: u64| {
        if tty {
            eprint!("\rĐang lập chỉ mục {:>3}%", pos * 100 / len.max(1));
        }
    };
    let built = StructuralIndex::build(src.bytes(), &progress, &AtomicBool::new(false));
    let secs = started.elapsed().as_secs_f64();
    if tty {
        eprint!("\r\x1b[2K");
    }
    let idx = built.with_context(|| format!("lập chỉ mục {} thất bại", path.display()))?;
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

/// `1536` → `1.50 KiB`.
fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit + 1 < UNITS.len() {
        v /= 1024.0;
        unit += 1;
    }
    format!("{v:.2} {}", UNITS[unit])
}

/// `12345678` → `12.345.678` (phân tách hàng nghìn kiểu Việt Nam).
fn group(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_helpers() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(1000), "1.000");
        assert_eq!(group(12_345_678), "12.345.678");
        assert_eq!(human(512), "512.00 B");
        assert_eq!(human(1536), "1.50 KiB");
        assert_eq!(human(3 * MIB), "3.00 MiB");
    }
}
