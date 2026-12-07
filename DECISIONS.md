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

## M3

20. **`Navigator` sở hữu dữ liệu qua `Arc`** (`Arc<dyn ByteSource>`, `Arc<StructuralIndex>`) thay vì
    mượn `&'a [u8]` như phác thảo `Navigator<'a>` trong spec: `TreeModel` (M4) cần giữ Navigator và
    cache checkpoint lâu dài — mượn sẽ thành struct tự tham chiếu. `ChildIter<'a>` vẫn mượn từ
    `&'a Navigator`. Thêm trait `ByteSource` (impl cho `FileSource` và `Vec<u8>`) để test chạy trên bộ nhớ.
21. **`checkpoints()` trả `Result<Arc<Vec<u64>>>`** (spec ghi `Arc<Vec<u64>>`): lập checkpoint phải
    duyệt con nên có thể gặp lỗi cú pháp. Phần tử 0 luôn là `c.start + 1`; chỉ cache container có
    `child_count > page`. Mutex bị poison vẫn dùng tiếp (dữ liệu chỉ là cache).
22. **Tìm `end` của container con bằng galloping search từ con trỏ** thay vì `binary_search` toàn
    index mỗi lần: con kế tiếp luôn nằm sau con trước trong danh sách container → O(log khoảng cách)
    và gần như không cache miss. Mảng 79 triệu phần tử: ~16 ns/con.
23. **Navigator validate nhẹ**: thiếu `:`/`,`, dấu phẩy thừa, key không phải chuỗi, từ khoá
    `true/false/null` sai → `Syntax { offset, expected }`. Số không được validate. Lỗi trả một lần
    rồi iterator kết thúc.
24. **`nth_child`** (thêm, spec không nêu): truy cập con thứ n qua checkpoint; trang đầu
    (`n < page`) không cần lập checkpoint.
25. **Thêm `root_entry()`, `container_of()`, `ChildEntry::start()`**: tiện ích dùng chung cho
    `path::resolve`, TreeModel (M4) và reveal (M5).
26. **`path.rs` làm luôn phần sinh JSONPath (`format_path`) ở M3** (spec xếp ở M4) vì `get` cần
    parser và lỗi `PathNotFound` cần in đường dẫn; nhờ vậy test round-trip format → parse có ngay.
    Parser chấp nhận thêm `["key"]` và `.key` chứa ký tự không phải định danh (gõ tay tiện hơn).
27. **Key trùng lặp → `resolve` lấy key đầu tiên** (serde_json lấy key cuối). Viewer hiển thị
    mọi key nên "đầu tiên" khớp với dòng người dùng thấy trước.
28. **`decode_string`** (`serde_json::from_slice::<String>`) có fallback lossy khi escape/UTF-8 sai
    → không panic. So khớp key không cấp phát nếu key thô không chứa `\`.
29. **Lỗi mới**: `InvalidPath { position, reason }`, `PathNotFound { path }` (không gắn offset dữ liệu).
30. **CLI**: tiến độ chỉ in khi stderr là terminal; lỗi in một dòng `Lỗi: …` và mã thoát 1 (không in
    backtrace của anyhow). `get -v` in loại, kích thước, offset, thời gian index/tra cứu ra stderr.
31. **Proptest so với chính văn bản đã serialize** (parse lại bằng serde_json) thay vì `Value` gốc,
    vì parser serde_json mặc định (không bật `float_roundtrip`) có thể lệch 1 ULP với số thực.
    Đã kiểm chứng test bắt lỗi bằng mutation (cài lỗi cố ý → proptest fail và thu gọn input).
