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

## M2

10. **`Span` đặt trong `index.rs`** (re-export ở gốc crate): dùng chung cho `RootValue` và
    `ChildEntry` (M3).
11. **`child_count` không đánh dấu `nonempty` ở mỗi byte**: khi gặp dấu mở, nhìn byte không-whitespace
    kế tiếp; nếu là `}`/`]` thì container rỗng, ngược lại `child_count = commas + 1`. Tương đương
    thuật toán spec với JSON hợp lệ nhưng bỏ được một thao tác ghi mỗi byte ở vòng lặp nóng.
    Hệ quả với JSON sai (không validate): `[1,]` cho `child_count = 2` — Navigator (M3) sẽ báo lỗi.
12. **Dấu đóng thừa sau gốc (`[1]]`) → `UnexpectedClose`** thay vì `TrailingData` (chẩn đoán rõ hơn);
    mọi byte thừa khác → `TrailingData`. Gốc bắt đầu bằng byte không hợp lệ → `Syntax`.
13. **`Unclosed.offset` = container trong cùng chưa đóng** (đỉnh stack, đúng spec).
14. **`build_with_config`** bổ sung bên cạnh `build` (dùng `Config::default()`) để test tiến độ/huỷ
    với chu kỳ nhỏ. Tiến độ/huỷ được kiểm tra theo khối `progress_interval` byte; luôn gọi
    `progress(len)` lần cuối khi xong.
15. **`StructuralIndex::containers()` và `memory_bytes()`** thêm cho CLI/test (spec không cấm).
16. **CLI `gen`**: tất định (không dùng crate `rand`), đơn vị `--size-mb` là MiB; `--depth` mặc định
    100.000. Chuỗi đơn lớn trong `mixed` = `min(size/2, 100 MiB)` → cần `--size-mb ≥ 200` để có
    chuỗi 100 MiB. Bản ghi trong `deep` lồng cố định 8 cấp.
17. **Test file > 4 GB**: file sparse `[` + lỗ 4,5 GB + `,1]` (builder không validate byte vô hướng
    nên lỗ byte 0 hợp lệ với index). Đánh dấu `#[ignore]` vì chậm ở debug; chạy:
    `cargo test --release -p jv-core -- --ignored`.
18. **Thêm `serde_json` làm dev-dependency của `jv-cli`** để kiểm tra dữ liệu `gen` sinh ra là JSON
    hợp lệ và số container khớp index (spec đã cho phép `serde_json`).
19. **Định dạng số trong CLI** dùng dấu `.` phân tách hàng nghìn (kiểu Việt Nam), đơn vị nhị phân
    (KiB/MiB/GiB).
