# DECISIONS

Các quyết định thiết kế khi spec chưa nêu rõ (ưu tiên KISS).

## M1

1. **`jv-gui`, `jv-cli` là stub không phụ thuộc** — YAGNI: chỉ thêm `eframe`/`rfd`/`clap`/`anyhow`
   ở milestone thực sự dùng (M2 cho CLI, M6 cho GUI), tránh build nặng sớm.
2. **`Config` đặt trong `lib.rs`** (spec mục 7 yêu cầu struct `Config` + `Default`, nhưng
   cây thư mục mục 4 không có file riêng). Giá trị mặc định: `page=1000`, `preview_chars=120`,
   `detail_max_bytes=1 MB`, `detail_raw_bytes=64 KB`, `progress_interval=64 MB`.
3. **`JvError::UnterminatedString.offset` = offset dấu `"` mở** — giúp người dùng tìm đúng chỗ
   chuỗi bắt đầu hỏng (offset cuối file không có giá trị chẩn đoán).
4. **Thêm `JvError::Syntax { offset, expected }`** cho lỗi cục bộ của Navigator (M3), khai báo
   sớm cùng các lỗi khác để `error.rs` hoàn chỉnh một lần.
5. **`scalar_end` dừng cả ở `:`** (ngoài `, } ]` và whitespace) để không nuốt dấu `:` khi
   JSON sai kiểu `{1:2}`; với JSON hợp lệ không khác biệt.
6. **`skip_ws`/`scalar_end` nhận `pos > len` không panic** (trả `pos`) — an toàn với dữ liệu lỗi.
7. **File chỉ có BOM → `EmptyFile`**; file chỉ whitespace vẫn mở được, `NoRootValue` do
   index (M2) báo.
8. **Thêm `FileSource::is_empty()` và `path()`**: `is_empty` do clippy `len_without_is_empty`
   yêu cầu; `path` cần cho GUI/CLI hiển thị tên file.
9. **Thêm hàm public `scan::is_ws`** dùng chung cho `skip_ws`, `scalar_end` và builder (DRY).
