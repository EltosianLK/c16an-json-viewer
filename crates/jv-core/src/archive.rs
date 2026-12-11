//! Nén một file thành `.zip` chuẩn: Deflate mức 9 (nén tối đa), Zip64 khi file lớn,
//! tên file gốc giữ nguyên (UTF-8, tiếng Việt có dấu). Mở được bằng Windows Explorer,
//! 7-Zip, WinRAR, `unzip`…
//!
//! Nén song song theo kỹ thuật của `pigz`: dữ liệu được cắt thành khối 1 MiB, mỗi khối
//! nén ở một luồng nhưng dùng 32 KiB cuối của khối trước làm từ điển (nên tỉ lệ nén gần
//! như nén một luồng), kết thúc bằng sync flush để các khối nối lại thành **một** luồng
//! Deflate hợp lệ. CRC-32 của từng khối được ghép bằng `crc32fast::Hasher::combine`.

use std::io::{Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crc32fast::Hasher;
use flate2::{Compress, Compression, FlushCompress, Status};

use crate::error::{JvError, Result};
use crate::output;
use crate::source::FileSource;

/// Kích thước khối nén độc lập.
const CHUNK: usize = 1 << 20;
/// Cửa sổ Deflate: phần cuối khối trước dùng làm từ điển cho khối sau.
const WINDOW: usize = 32 << 10;
/// Số khối mỗi luồng nhận trong một lượt (cân bằng tải vs. bộ nhớ đệm).
const CHUNKS_PER_THREAD: usize = 4;
/// Số luồng nén tối đa.
const MAX_THREADS: usize = 16;
/// Từ ngưỡng này dùng Zip64: dữ liệu khó nén có thể phình nhẹ và vượt giới hạn 4 GiB.
const ZIP64_THRESHOLD: u64 = 0xF000_0000;

/// Kết quả nén.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipSummary {
    /// Kích thước dữ liệu gốc (byte).
    pub uncompressed: u64,
    /// Kích thước file `.zip` tạo ra (byte).
    pub archive: u64,
}

/// File `.zip` mặc định cho `input`: `du_lieu.json` → `du_lieu.zip`;
/// đuôi khác giữ lại để không trùng tên: `a.txt` → `a.txt.zip`.
pub fn zip_path(input: &Path) -> PathBuf {
    match input.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("json") => input.with_extension("zip"),
        _ => {
            let mut name = input.as_os_str().to_owned();
            name.push(".zip");
            PathBuf::from(name)
        }
    }
}

/// Nén file `input` thành `out` (mặc định [`zip_path`]): giữ nguyên tên file và thời gian
/// sửa đổi, giữ từng byte (kể cả BOM). Từ chối khi `out` chính là `input`.
pub fn zip_file(
    input: &Path,
    out: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<ZipSummary> {
    output::ensure_distinct(input, out)?;
    let src = FileSource::open(input)?;
    let name = input
        .file_name()
        .map_or_else(|| "data.json".into(), |n| n.to_string_lossy());
    let modified = std::fs::metadata(input)
        .and_then(|m| m.modified())
        .unwrap_or_else(|_| SystemTime::now());
    zip_to_file(src.raw_bytes(), &name, modified, out, progress, cancel)
}

/// Nén `bytes` thành file `out` chứa đúng một mục tên `entry_name`, thời gian sửa đổi
/// `modified`. Ghi an toàn qua file tạm ([`output::write_atomically`]); `progress` nhận số
/// byte gốc đã nén; `cancel` bật → [`JvError::Cancelled`].
pub fn zip_to_file(
    bytes: &[u8],
    entry_name: &str,
    modified: SystemTime,
    out: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<ZipSummary> {
    let zip64 = bytes.len() as u64 >= ZIP64_THRESHOLD;
    let entry = Entry::new(entry_name, bytes.len() as u64, modified, zip64);
    output::write_atomically(out, |w| write_zip(w, &entry, bytes, progress, cancel))
}

fn io(source: std::io::Error) -> JvError {
    JvError::Output { source }
}

/// Phần đầu (CRC, kích thước chưa biết) → dữ liệu nén → ghi lại phần đầu → thư mục trung tâm.
fn write_zip<W: Write + Seek>(
    w: &mut W,
    entry: &Entry<'_>,
    bytes: &[u8],
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<ZipSummary> {
    w.write_all(&entry.local_header(0, 0)).map_err(io)?;
    let (crc, compressed) = deflate_parallel(bytes, w, progress, cancel)?;
    let data_end = w.stream_position().map_err(io)?;
    // Phần đầu có độ dài cố định nên ghi đè tại chỗ được.
    w.seek(SeekFrom::Start(0)).map_err(io)?;
    w.write_all(&entry.local_header(crc, compressed))
        .map_err(io)?;
    w.seek(SeekFrom::Start(data_end)).map_err(io)?;
    let tail = entry.central_directory(crc, compressed, data_end);
    w.write_all(&tail).map_err(io)?;
    Ok(ZipSummary {
        uncompressed: bytes.len() as u64,
        archive: data_end + tail.len() as u64,
    })
}

// ---------------------------------------------------------------- nén song song

/// Một khối đã nén kèm CRC của dữ liệu gốc.
struct Piece {
    data: Vec<u8>,
    crc: Hasher,
}

fn thread_count() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(MAX_THREADS))
}

fn chunk_range(i: usize, len: usize) -> Range<usize> {
    (i * CHUNK).min(len)..((i + 1) * CHUNK).min(len)
}

/// Nén toàn bộ `bytes` thành một luồng Deflate ghi ra `w`. Trả (CRC-32, số byte nén).
fn deflate_parallel(
    bytes: &[u8],
    w: &mut impl Write,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<(u32, u64)> {
    let threads = thread_count();
    let total = bytes.len().div_ceil(CHUNK).max(1);
    let mut crc = Hasher::new();
    let mut written = 0u64;
    for first in (0..total).step_by(threads * CHUNKS_PER_THREAD) {
        if cancel.load(Ordering::Relaxed) {
            return Err(JvError::Cancelled);
        }
        let last = (first + threads * CHUNKS_PER_THREAD).min(total);
        for piece in compress_batch(bytes, first..last, total, threads)? {
            w.write_all(&piece.data).map_err(io)?;
            written += piece.data.len() as u64;
            crc.combine(&piece.crc);
        }
        progress(chunk_range(last - 1, bytes.len()).end as u64);
    }
    Ok((crc.finalize(), written))
}

/// Nén các khối `chunks` trên tối đa `threads` luồng, trả theo đúng thứ tự.
fn compress_batch(
    bytes: &[u8],
    chunks: Range<usize>,
    total: usize,
    threads: usize,
) -> Result<Vec<Piece>> {
    let per_thread = chunks.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let handles: Vec<_> = chunks
            .clone()
            .step_by(per_thread)
            .map(|start| {
                let end = (start + per_thread).min(chunks.end);
                s.spawn(move || {
                    (start..end)
                        .map(|i| deflate_chunk(bytes, i, total))
                        .collect::<Result<Vec<_>>>()
                })
            })
            .collect();
        let mut pieces = Vec::with_capacity(chunks.len());
        for handle in handles {
            let done = handle
                .join()
                .map_err(|_| compress_error(crate::i18n::t("luồng nén dừng bất thường")))?;
            pieces.extend(done?);
        }
        Ok(pieces)
    })
}

fn compress_error(reason: &str) -> JvError {
    io(std::io::Error::other(crate::tr!(
        "lỗi nén Deflate: {0}",
        reason
    )))
}

/// Nén khối thứ `i`. Khối cuối kết thúc luồng (`Finish`); khối khác dừng ở ranh giới byte
/// (`Sync`) để nối được với khối sau.
fn deflate_chunk(bytes: &[u8], i: usize, total: usize) -> Result<Piece> {
    let range = chunk_range(i, bytes.len());
    let input = &bytes[range.clone()];
    let mut c = Compress::new(Compression::best(), false);
    if range.start > 0 {
        let dict = &bytes[range.start.saturating_sub(WINDOW)..range.start];
        c.set_dictionary(dict)
            .map_err(|e| compress_error(&e.to_string()))?;
    }
    let is_last = i + 1 == total;
    let flush = if is_last {
        FlushCompress::Finish
    } else {
        FlushCompress::Sync
    };
    let mut data = Vec::with_capacity(input.len() / 3 + 4096);
    loop {
        if data.capacity() - data.len() < 1024 {
            data.reserve(data.capacity().max(4096));
        }
        let consumed = usize::try_from(c.total_in()).unwrap_or(input.len());
        let status = c
            .compress_vec(&input[consumed.min(input.len())..], &mut data, flush)
            .map_err(|e| compress_error(&e.to_string()))?;
        let all_in = c.total_in() == input.len() as u64;
        // Sync flush xong khi đã nhận hết đầu vào và bộ đệm ra còn chỗ trống.
        let flushed = !is_last && all_in && data.len() < data.capacity();
        if status == Status::StreamEnd || flushed {
            break;
        }
    }
    let mut crc = Hasher::new();
    crc.update(input);
    Ok(Piece { data, crc })
}

// ---------------------------------------------------------------- định dạng ZIP

/// Bit 11: tên file mã hoá UTF-8.
const FLAG_UTF8: u16 = 1 << 11;
/// Phương thức nén Deflate.
const METHOD_DEFLATE: u16 = 8;

/// Thông tin một mục trong file zip.
struct Entry<'a> {
    name: &'a [u8],
    size: u64,
    zip64: bool,
    dos_time: u16,
    dos_date: u16,
    unix_time: u32,
}

impl<'a> Entry<'a> {
    fn new(name: &'a str, size: u64, modified: SystemTime, zip64: bool) -> Self {
        let secs = modified
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let (dos_time, dos_date) = dos_datetime(secs);
        Self {
            name: name.as_bytes(),
            size,
            zip64,
            dos_time,
            dos_date,
            unix_time: u32::try_from(secs).unwrap_or(u32::MAX),
        }
    }

    fn version(&self) -> u16 {
        if self.zip64 {
            45
        } else {
            20
        }
    }

    /// Kích thước 32-bit; ở chế độ Zip64 ghi `0xFFFFFFFF` và giá trị thật nằm ở trường phụ.
    fn size32(&self, value: u64) -> u32 {
        if self.zip64 {
            u32::MAX
        } else {
            u32::try_from(value).unwrap_or(u32::MAX)
        }
    }

    /// Trường phụ: Zip64 (kích thước 64-bit) + Extended Timestamp (giờ UTC chính xác).
    fn extra(&self, compressed: u64) -> Vec<u8> {
        let mut e = Vec::new();
        if self.zip64 {
            put16(&mut e, 0x0001);
            put16(&mut e, 16);
            put64(&mut e, self.size);
            put64(&mut e, compressed);
        }
        put16(&mut e, 0x5455);
        put16(&mut e, 5);
        e.push(1); // chỉ có thời gian sửa đổi
        put32(&mut e, self.unix_time);
        e
    }

    /// Phần chung của local header và central header, từ "version needed" tới độ dài trường phụ.
    fn common(&self, h: &mut Vec<u8>, crc: u32, compressed: u64, extra: &[u8]) {
        put16(h, self.version());
        put16(h, FLAG_UTF8);
        put16(h, METHOD_DEFLATE);
        put16(h, self.dos_time);
        put16(h, self.dos_date);
        put32(h, crc);
        put32(h, self.size32(compressed));
        put32(h, self.size32(self.size));
        put16(h, len16(self.name.len()));
        put16(h, len16(extra.len()));
    }

    fn local_header(&self, crc: u32, compressed: u64) -> Vec<u8> {
        let extra = self.extra(compressed);
        let mut h = Vec::new();
        put32(&mut h, 0x0403_4b50);
        self.common(&mut h, crc, compressed, &extra);
        h.extend_from_slice(self.name);
        h.extend_from_slice(&extra);
        h
    }

    /// Thư mục trung tâm + (Zip64 end record + locator) + end of central directory.
    fn central_directory(&self, crc: u32, compressed: u64, offset: u64) -> Vec<u8> {
        let extra = self.extra(compressed);
        let mut t = Vec::new();
        put32(&mut t, 0x0201_4b50);
        put16(&mut t, self.version()); // tạo bởi: MS-DOS/Windows
        self.common(&mut t, crc, compressed, &extra);
        put16(&mut t, 0); // độ dài chú thích
        put16(&mut t, 0); // số đĩa
        put16(&mut t, 0); // thuộc tính trong
        put32(&mut t, 0); // thuộc tính ngoài
        put32(&mut t, 0); // offset local header
        t.extend_from_slice(self.name);
        t.extend_from_slice(&extra);
        let cd_size = t.len() as u64;
        if self.zip64 {
            zip64_end(&mut t, cd_size, offset);
        }
        put32(&mut t, 0x0605_4b50);
        put32(&mut t, 0); // số đĩa
        put16(&mut t, 1);
        put16(&mut t, 1);
        put32(&mut t, u32::try_from(cd_size).unwrap_or(u32::MAX));
        put32(&mut t, u32::try_from(offset).unwrap_or(u32::MAX));
        put16(&mut t, 0); // độ dài chú thích
        t
    }
}

/// Zip64 end of central directory record + locator (thư mục trung tâm bắt đầu tại `offset`).
fn zip64_end(t: &mut Vec<u8>, cd_size: u64, offset: u64) {
    let record_at = offset + cd_size;
    put32(t, 0x0606_4b50);
    put64(t, 44);
    put16(t, 45);
    put16(t, 45);
    put32(t, 0);
    put32(t, 0);
    put64(t, 1);
    put64(t, 1);
    put64(t, cd_size);
    put64(t, offset);
    put32(t, 0x0706_4b50);
    put32(t, 0);
    put64(t, record_at);
    put32(t, 1);
}

fn len16(n: usize) -> u16 {
    u16::try_from(n).unwrap_or(u16::MAX)
}

fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

fn put64(v: &mut Vec<u8>, x: u64) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Giây Unix (UTC) → (giờ, ngày) kiểu MS-DOS. Trước 1980 → 1980-01-01 00:00.
fn dos_datetime(secs: u64) -> (u16, u16) {
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX / 2);
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    if !(1980..=2107).contains(&year) {
        return (0, (1 << 5) | 1);
    }
    let time = ((rem / 3600) << 11) | (((rem % 3600) / 60) << 5) | ((rem % 60) / 2);
    let date = ((year - 1980) << 9) | (i64::from(month) << 5) | i64::from(day);
    (
        u16::try_from(time).unwrap_or(0),
        u16::try_from(date).unwrap_or(0),
    )
}

/// Số ngày kể từ 1970-01-01 → (năm, tháng, ngày) theo lịch Gregory (thuật toán H. Hinnant).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (
        year,
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read};
    use std::time::Duration;

    /// 2026-12-08 15:30:20 UTC.
    const T: u64 = 1_796_743_820;

    fn zip_bytes(data: &[u8], name: &str, zip64: bool) -> Vec<u8> {
        let entry = Entry::new(
            name,
            data.len() as u64,
            UNIX_EPOCH + Duration::from_secs(T),
            zip64,
        );
        let mut out = Cursor::new(Vec::new());
        write_zip(&mut out, &entry, data, &|_| {}, &AtomicBool::new(false)).unwrap();
        out.into_inner()
    }

    /// Đọc lại bằng crate `zip` (crate này kiểm tra CRC khi đọc hết dữ liệu).
    fn unzip(archive: Vec<u8>) -> (String, Vec<u8>) {
        let mut z = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
        assert_eq!(z.len(), 1);
        let mut f = z.by_index(0).unwrap();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        (f.name().to_string(), data)
    }

    /// JSON giả lập danh sách bản ghi, ~`n` byte.
    fn sample(n: usize) -> Vec<u8> {
        let mut s = String::from("[");
        let mut i = 0u64;
        while s.len() < n {
            let x = i.wrapping_mul(2_654_435_761) % 1_000_000_007;
            s.push_str(&format!(
                r#"{{"ma_kh":"KH{i:07}","ten":"Nguyễn Văn {}","so_du":{x},"hang":{}}},"#,
                x % 97,
                x % 5 + 1
            ));
            i += 1;
        }
        s.push_str("0]");
        s.into_bytes()
    }

    #[test]
    fn round_trip_keeps_name_and_bytes() {
        let data = "\u{feff}{\"tên\": \"Việt Nam\"}".as_bytes();
        let (name, back) = unzip(zip_bytes(data, "dữ liệu mẫu.json", false));
        assert_eq!(name, "dữ liệu mẫu.json");
        assert_eq!(back, data, "giữ nguyên từng byte, kể cả BOM");
    }

    #[test]
    fn multi_chunk_round_trip_and_ratio_close_to_single_thread() {
        let data = sample(CHUNK * 3 + 12_345);
        let archive = zip_bytes(&data, "a.json", false);
        let size = archive.len();
        assert_eq!(unzip(archive).1, data);
        let mut single = flate2::write::DeflateEncoder::new(Vec::new(), Compression::best());
        single.write_all(&data).unwrap();
        let single = single.finish().unwrap().len();
        let overhead = size as f64 / single as f64;
        assert!(
            overhead < 1.01,
            "nén song song chỉ được lớn hơn < 1%: {overhead}"
        );
        assert!(
            size * 4 < data.len(),
            "JSON phải nén tốt: {size} / {}",
            data.len()
        );
    }

    #[test]
    fn zip64_layout_is_readable() {
        let data = sample(CHUNK + 7);
        let (name, back) = unzip(zip_bytes(&data, "lon.json", true));
        assert_eq!((name.as_str(), back), ("lon.json", data));
    }

    #[test]
    fn empty_input() {
        assert_eq!(unzip(zip_bytes(b"", "rong.json", false)).1, b"");
    }

    #[test]
    fn modified_time_is_stored() {
        let archive = zip_bytes(b"[]", "a.json", false);
        let mut z = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
        let f = z.by_index(0).unwrap();
        let t = f.last_modified().unwrap();
        assert_eq!(
            (
                t.year(),
                t.month(),
                t.day(),
                t.hour(),
                t.minute(),
                t.second()
            ),
            (2026, 12, 8, 15, 30, 20)
        );
    }

    #[test]
    fn zip_path_replaces_json_extension() {
        assert_eq!(zip_path(Path::new("/d/a.json")), Path::new("/d/a.zip"));
        assert_eq!(zip_path(Path::new("/d/a.JSON")), Path::new("/d/a.zip"));
        assert_eq!(zip_path(Path::new("/d/a.txt")), Path::new("/d/a.txt.zip"));
        assert_eq!(zip_path(Path::new("/d/a")), Path::new("/d/a.zip"));
    }

    #[test]
    fn zip_to_file_writes_and_cancel_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("a.zip");
        let data = sample(10_000);
        let now = SystemTime::now();
        let s = zip_to_file(&data, "a.json", now, &out, &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(s.archive, std::fs::metadata(&out).unwrap().len());
        assert_eq!(s.uncompressed, data.len() as u64);
        let other = dir.path().join("b.zip");
        let cancelled = zip_to_file(
            &data,
            "a.json",
            now,
            &other,
            &|_| {},
            &AtomicBool::new(true),
        );
        assert!(matches!(cancelled, Err(JvError::Cancelled)));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn zip_file_keeps_file_name_and_refuses_self() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("Báo cáo T12.json");
        std::fs::write(&input, "\u{feff}[1, 2]").unwrap();
        let out = zip_path(&input);
        zip_file(&input, &out, &|_| {}, &AtomicBool::new(false)).unwrap();
        let (name, data) = unzip(std::fs::read(&out).unwrap());
        assert_eq!(name, "Báo cáo T12.json");
        assert_eq!(data, std::fs::read(&input).unwrap());
        let same = zip_file(&input, &input, &|_| {}, &AtomicBool::new(false));
        assert!(matches!(same, Err(JvError::SameFile { .. })));
    }

    #[test]
    fn calendar_conversion() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(
            civil_from_days(i64::try_from(T / 86_400).unwrap()),
            (2026, 12, 8)
        );
        assert_eq!(
            dos_datetime(0),
            (0, (1 << 5) | 1),
            "trước 1980 → 1980-01-01"
        );
    }
}
