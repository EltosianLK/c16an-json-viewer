# DECISIONS

Các quyết định thiết kế khi spec chưa nêu rõ (ưu tiên KISS).

> "spec" trong tài liệu này là bản yêu cầu thiết kế nội bộ (không công khai); số mục chỉ để tra cứu nội bộ.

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

## M4

32. **`TreeModel::new` nhận `Arc<dyn ByteSource>`** thay vì `Arc<FileSource>`: `Arc<FileSource>` vẫn
    truyền thẳng được (tự ép kiểu), còn test dùng `Vec<u8>`. Có thêm `with_config` cho cấu hình đầy đủ.
33. **`depth: u32`** thay vì `u16` như phác thảo: spec yêu cầu lồng ≥ 100.000 cấp, vượt giới hạn
    65.535 của `u16`.
34. **Mọi nút có `parent: Option<NodeId>`** (kể cả nút nhóm) thay cho `parent_value` trong
    `NodeKind::Value`: dùng cho phím ← "nhảy về cha" và dựng path (bỏ qua nút nhóm).
35. **`page` của cây tối thiểu 2 (`MIN_PAGE`)**: với `page = 1`, bước nhóm không bao giờ tăng
    (1 × 1 = 1) → vòng lặp vô hạn. Giá trị nhỏ hơn được nâng lên. Navigator vẫn nhận `page ≥ 1`.
36. **Số nhóm mỗi cấp ≤ `page`** đúng theo công thức spec (`step *= page` khi `len > step·page`):
    30 phần tử với page 3 → `[0 … 26]`, `[27 … 29]` rồi chia tiếp khi bung.
37. **Trang cuối của container kiểm tra dấu đóng**: index đếm con bằng dấu phẩy nên `[1 2]` có
    `child_count = 1`; lấy đúng 1 con sẽ che mất lỗi. Khi dải chạm cuối container, cây đọc thêm một
    bước — phải gặp dấu đóng, không thì báo `Syntax { offset }`.
38. **Lỗi khi bung → nút giữ nguyên thu gọn, `children` vẫn `None`** (bung lại sẽ thử lại).
39. **Nhãn nút**: gốc `$`; con của object → key đã decode; con của array → `[i]`; nhóm → `[a … b]`.
    `path_of(nút nhóm)` = đường dẫn của container chứa nó. Thêm `segments_of()` để test/CLI dùng.
40. **Preview chuỗi**: có dấu `"` hai đầu (phân biệt `"123"` với `123`); ký tự điều khiển hiển thị
    dạng escape (`\n`, `\u{1}`) để luôn một dòng. Chỉ decode tiền tố ≤ `120 × 6 + 2` byte (escape
    `\uXXXX` dài nhất 6 byte/ký tự), lùi về ranh giới UTF-8 và ranh giới escape trước khi decode.
41. **Detail**: lỗi pretty-print (cú pháp sai, hoặc lồng quá giới hạn 128 cấp của serde_json) →
    hiển thị raw + thông báo. Nhờ giới hạn này của serde_json, detail không thể tràn stack.
42. **`human_size` chuyển vào `jv-core::preview`**, CLI dùng chung (DRY); đơn vị byte không có số lẻ
    (`512 B`).
43. **Phương thức nội bộ `PathParser::expect` đổi tên thành `consume`** để không nhầm với
    `Option::expect` khi rà quy tắc "không `unwrap`/`expect`".
44. **Test chia `tests/common/mod.rs`** (bộ sinh JSON ngẫu nhiên) cho 2 proptest (DRY).

## M5

45. **`search.rs` có 3 mức API**: `find_next` (đúng chữ ký spec, không tiến độ), `find_in_range`
    (theo khối 64 MiB, báo tiến độ, huỷ được; khối gối nhau `needle.len() − 1` byte để không bỏ sót
    kết quả vắt qua ranh giới) và `find_wrapping` (tìm tới cuối rồi quay vòng từ đầu — cho F3).
    Luồng nền do GUI quản lý; core chỉ cung cấp hàm thuần có `progress`/`cancel`.
46. **`reveal(offset)` trả nút nhỏ nhất chứa offset**: offset trong key / đúng dấu mở / trong giá trị
    vô hướng → nút giá trị đó; trên `,` `:` whitespace hoặc dấu đóng → container; ngoài giá trị gốc →
    gốc. Trang chứa offset tìm bằng binary search trên checkpoint, đi xuống các cấp nhóm và trong
    trang bằng binary search (không duyệt tuần tự).
47. **Proptest reveal mạnh hơn spec mục 8.3**: ngoài "span chứa offset" còn kiểm tra nút là nhỏ nhất
    (không con nào chứa offset) và đang hiển thị (mọi tổ tiên đã bung). Đã kiểm chứng bằng mutation.

## M6

48. **GUI tách 4 module theo trách nhiệm**: `job.rs` (luồng nền + `mpsc`, drop = huỷ), `document.rs`
    (file đang mở: cây, dòng chọn, cuộn — không phụ thuộc egui), `app.rs` (trạng thái + hành động +
    phím tắt), `view.rs` (chỉ vẽ). `JvApp::draw(&mut Ui)` không cần `eframe::Frame` nên test
    headless chạy được qua `egui::Context::run_ui`.
49. **Ctrl+C xử lý qua `Event::Copy`**: egui-winit đổi Ctrl+C thành sự kiện `Copy`, không phải phím
    `C`. Phím điều hướng/copy chỉ xử lý khi không ô nhập nào có focus; Ctrl+O/Ctrl+F/F3 luôn nhận.
50. **Phím bổ sung ngoài spec**: Home/End/PageUp/PageDown (20 dòng) — cần thiết khi có hàng triệu dòng.
51. **Giới hạn hiển thị**: thụt lề tối đa 48 cấp, sâu hơn hiện `⋯N` ở đầu dòng (file lồng 100.000
    cấp vẫn vẽ được); panel chi tiết hiển thị tối đa 256 KB; "Copy value" từ chối giá trị > 16 MB
    (báo trên status bar) để không treo clipboard.
52. **Lỗi khi mở file mới không xoá file đang xem**; status bar hiển thị lỗi kèm offset và thời gian
    mở file thành công.
53. **Reveal không chặn UI**: job tìm kiếm ở luồng nền gọi thêm `Navigator::warm_path(offset)` để
    lập và cache checkpoint của mọi container trên đường đi; `TreeModel` giữ `Arc<Navigator>`
    (`shared_navigator()`) nên cache dùng chung. Luồng UI chỉ còn bung các trang cần thiết
    (~50 ms với mảng 71 triệu phần tử thay vì ~0,9 s).
54. **Lỗi đã bắt nhờ chạy GUI thật**: `poll_jobs` từng `take()` job tìm kiếm mỗi frame (kể cả khi
    chưa xong) → job bị drop = huỷ ngầm. Test headless với file nhỏ không lộ vì job xong trước frame
    kế tiếp. Đã sửa và thêm test hồi quy dùng job chậm.
55. **eframe dùng renderer wgpu** (mặc định của 0.38). Trên Linux cần `libxkbcommon-x11` lúc chạy và
    một driver Vulkan/GL (đã kiểm thử trong Xvfb với Mesa lavapipe). `preview::group_digits` chuyển
    vào core để GUI và CLI dùng chung (DRY).

## M7

56. **Không tối ưu thêm ở M7**: mọi tiêu chí hiệu năng mục 9 đã đạt với biên an toàn (index
    525–679 MiB/s so với mục tiêu 500; mở 1 GB trong ~1,1 s so với mục tiêu 3 s). SIMD và index đa
    luồng để dành cho phase 2 (YAGNI).
57. **`rust-version = "1.95"`** khai báo ở workspace, theo yêu cầu tối thiểu của egui 0.38.
58. **Ảnh chụp trong `docs/`** lấy từ GUI thật chạy trong Xvfb, mở file `mixed` 1 GiB. Bước
    điều khiển dùng XTest: phím mũi tên, Ctrl+F, gõ chuỗi, Enter, F3.
59. **Logo c16an** lấy từ artifact thiết kế "Logo c16an" của người dùng, gồm biểu tượng và chữ
    "c16an", màu navy `#0E2A47` và cam `#E8912D`.
    - `docs/logo.svg` là biểu tượng; `docs/logo-c16an.svg/.png` là bản đầy đủ có chữ, dùng ở đầu README.
    - `crates/jv-gui/assets/icon.png` (256 px, render bằng Chromium) được nhúng bằng
      `include_bytes!` làm icon cửa sổ. Nếu decode lỗi thì dùng icon mặc định, vì icon chỉ để trang
      trí. Có test kiểm tra PNG decode được.
    - Toolbar hiển thị chữ "c16an" theo bản nền tối của logo ("c16" trắng, "an" cam), vẽ bằng
      `RichText` nên không cần thêm thư viện tải ảnh.

## Tối ưu giao diện (sau M7)

60. **Khung ứng dụng**: thanh menu (Tệp, Sửa, Xem, Trợ giúp), toolbar gồm logo, thông tin file và ô
    tìm kiếm, panel chi tiết bên phải, thanh trạng thái (thông báo bên trái, số dòng bên phải).
    Bố cục theo mẫu "app shell" cho công cụ xem dữ liệu: dày thông tin, viền 1px, ưu tiên bàn phím.
61. **Lệnh dùng chung (`command.rs`)**: menu, phím tắt và nút cùng gọi `JvApp::run(Command)`.
    `Command::enabled` quyết định mục menu có bị làm xám hay không. Bảng phím tắt `SHORTCUTS` là
    nguồn duy nhất cho bảng hiển thị.
62. **Màu (`theme.rs`)**: nền slate trung tính, màu nhấn cam c16an cho chọn, rê và focus. Có hai
    bảng màu tối/sáng, mặc định theo hệ điều hành. Test tự động kiểm mọi màu chữ đạt tương phản
    WCAG AA (≥ 4,5:1) trên nền panel và nền ô nhập.
63. **Dòng cây bấm được cả chiều ngang**: nhấp bất kỳ đâu trên dòng để chọn; nhấp mũi tên hoặc
    nhấp đúp để bung/thu. Dòng đang chọn có nền cam nhạt và vạch cam bên trái; rê chuột có nền
    nhạt. Nhãn không chọn được chữ nên không "giành" click của dòng.
64. **Màn hình chào**: logo, tên ứng dụng, nút "Mở file…" màu cam (chữ navy, tương phản 5,9:1),
    gợi ý kéo-thả và liên kết bảng phím tắt. Khi kéo file qua cửa sổ có lớp phủ "Thả file để mở".
65. **Không thêm "Tìm trước" (Shift+F3)**: cần tìm ngược trong core, để dành khi có nhu cầu (YAGNI).
66. **Icon file .exe**: thư mục `icon/` chứa `c16an.svg` (nguồn), `c16an.ico` (16–256 px, render
    bằng Chromium) và `c16an-256.png` (icon cửa sổ và logo màn hình chào). `build.rs` của jv-gui
    và jv-cli dùng chung `icon/windows_icon.rs` để nhúng `.ico` khi build cho Windows (crate
    `winresource`); target khác thì không làm gì.
67. **Gộp CLI và GUI thành một file `c16an-json-viewer`**: `jv-cli` tách thành thư viện
    (`jv_cli::run`, `is_cli_invocation`) cộng một binary mỏng. Binary của crate `jv-gui` đổi tên
    thành `c16an-json-viewer`: nếu tham số đầu là `index`/`get`/`gen`/`help`/`--help`/`--version`
    thì chạy CLI, còn lại mở giao diện (tham số là file cần mở).
68. **Windows: ứng dụng console, không dùng `windows_subsystem = "windows"`** (thay cho cách cũ chỉ
    ẩn console). Lý do: ở chế độ GUI subsystem, `cmd` không chờ chương trình, mất mã thoát, và
    `get … > out.json` không tin cậy. Khi mở giao diện, nếu console chỉ thuộc tiến trình này (mở bằng
    nhấp đúp) thì gọi `FreeConsole` để đóng cửa sổ đen. Hai lời gọi WinAPI (`unsafe`, có
    `// SAFETY:`) nằm riêng trong `jv-gui/src/console.rs`; quy tắc "unsafe chỉ ở source.rs" áp dụng
    cho jv-core.
69. **Mời cafe bằng link MoMo, không để thông tin ngân hàng trong repo**: repo công khai nên số tài
    khoản/QR ngân hàng (dù ở README hay trong mã nguồn) đều lộ. Menu Trợ giúp → "Mời tác giả ly
    cafe" chỉ mở `DONATE_URL` (trang MoMo) bằng trình duyệt qua `ctx.open_url`; không thêm cửa sổ
    hay ảnh nhúng nào (KISS).
70. **Kiểm tra cấu trúc là một bộ duyệt riêng, không sửa bộ lập chỉ mục**: index giữ nguyên tốc độ
    (~600 MiB/s) để mở file nhanh; kiểm tra chặt chẽ RFC 8259 chạy khi người dùng yêu cầu (F7, menu
    Công cụ, lệnh `check`). Bộ duyệt là máy trạng thái lặp + ngăn xếp tường minh (không đệ quy,
    100.000 cấp vẫn an toàn), dừng ở lỗi đầu tiên (Fail Fast) với offset chính xác.
71. **Một bộ duyệt cho kiểm tra, compact và pretty (DRY)**: `format::Walker` phát token qua trait
    `Emit`; `Discard` (chỉ kiểm tra), `Compact`, `Pretty` là ba cách nhận token. Ghi ra file và kiểm tra
    xảy ra trong cùng một lượt; token được chép nguyên văn từ file nên số và chuỗi giữ cách viết gốc.
72. **Kiểm tra theo ngữ pháp, không theo giá trị**: `1e999` và `\uD800` lẻ hợp lệ theo ngữ pháp RFC 8259
    nên không báo lỗi (khác `serde_json`, vốn giới hạn theo `f64` và từ chối surrogate lẻ).
73. **Ghi file an toàn**: `format_to_file` ghi vào `<out>.part`, đổi tên khi thành công, xoá file
    tạm khi lỗi/huỷ; `ensure_distinct` từ chối ghi đè lên file đầu vào (đang được mmap).
74. **Báo lỗi bằng dòng/cột + đoạn trích (`location::Diagnostic`)**, tính ở luồng nền ngay khi có
    lỗi (đếm dòng bằng vòng lặp đơn giản được vector hoá, chỉ chạy một lần). Dùng chung cho CLI
    (`check`, `index`, `get`) và GUI (cửa sổ lỗi, mở file hỏng). GUI nạp sẵn đường tới nút lỗi ở luồng
    nền (`warm_path`) để nhảy tới không làm khựng giao diện.
75. **Panel chi tiết dùng bộ định dạng mới thay cho `serde_json::to_string_pretty`**: bản cũ sắp xếp
    lại khoá theo bảng chữ cái (hiển thị sai so với file) và đổi cách viết số. Kết quả giới hạn 4 lần
    kích thước giá trị gốc; vượt (lồng quá sâu) thì hiện raw.
76. **Nén `.zip` Deflate mức 9, không dùng định dạng nén mạnh hơn (LZMA, Zstandard)**: "tối ưu dung
    lượng" nhưng file phải mở được ngay bằng Windows Explorer ở máy người nhận (đối tác, đồng nghiệp)
    mà không cài thêm phần mềm; Explorer chỉ đọc chắc chắn Deflate.
77. **Nén song song kiểu `pigz`, tự viết vùng chứa ZIP (không dùng crate `zip` để ghi)**: Deflate một
    luồng chỉ ~40 MiB/s (1 GiB mất ~25 s). Cắt khối 1 MiB, mỗi khối dùng 32 KiB cuối khối trước làm
    từ điển và kết thúc bằng sync flush nên các khối nối thành một luồng Deflate hợp lệ, tỉ lệ nén gần
    như một luồng (test khẳng định chênh < 1%). CRC-32 từng khối ghép bằng `crc32fast::combine`. Crate
    `zip` không nhận luồng nén sẵn, nên phần vùng chứa (local header, central directory, Zip64,
    cờ UTF-8, giờ DOS + Extended Timestamp) được viết tay (~150 dòng) và kiểm chứng bằng crate `zip`
    (dev-dependency), `unzip -t` và `zipfile` của Python. `flate2` dùng backend `zlib-rs` (Rust thuần,
    có `set_dictionary`, không cần trình biên dịch C).
78. **Zip64 từ 0xF000_0000 byte**, không đợi đúng 4 GiB: dữ liệu khó nén có thể phình nhẹ; quyết định
    trước khi nén để phần đầu có độ dài cố định và ghi lại tại chỗ (seek) sau khi biết CRC/kích thước,
    không cần data descriptor.
79. **Nén nguyên file gốc (`raw_bytes`, kể cả BOM), không yêu cầu JSON hợp lệ**: nén là thao tác trên
    file, không phải trên dữ liệu JSON. Tên mục lấy từ tên file, giờ sửa đổi lấy từ file gốc. Ghi qua
    `output::write_atomically` (tách từ `format`, dùng chung) nên huỷ/lỗi không để lại file dở dang.
80. **Sửa bằng bản vá trên byte (`edit::Patch`), không dựng cây giá trị trong RAM**: mỗi thao tác là
    "thay `old` tại `start` bằng `new`" nên phần không sửa giữ nguyên từng byte (thụt lề, thứ tự khoá,
    cách viết số, escape), và bản vá tự đảo ngược được: hoàn tác/làm lại chỉ là áp bản vá ngược/xuôi
    (`edit::History`), không giới hạn số bước, chỉ tốn RAM bằng phần đã sửa. Bản vá kiểm tra `old` còn
    khớp trước khi áp (Fail Fast).
81. **Sau mỗi lần sửa, áp bản vá và lập chỉ mục lại toàn bộ ở luồng nền** thay cho cập nhật chỉ mục
    tăng dần. Đơn giản, luôn đúng (phần tử thêm/xoá hiển thị đúng, nhóm dải đánh số lại đúng), đủ nhanh
    cho thao tác thủ công (~0,7 s / 256 MiB, ~2,6 s / 1 GiB). Cập nhật tăng dần (dời offset các container
    sau chỗ sửa) là hướng tối ưu nếu cần sửa file nhiều GB thường xuyên (YAGNI lúc này). Đổi lại, lần sửa
    đầu tiên chuyển dữ liệu từ mmap sang RAM; nhờ vậy file gốc không còn bị ánh xạ, lưu đè được cả trên
    Windows (Windows không cho thay file đang được ánh xạ).
82. **Giá trị nhập được kiểm tra chặt chẽ trước khi tạo bản vá**: `edit::check_value` dùng chính bộ
    kiểm tra RFC 8259 (#70), lỗi báo dòng/cột trong ô nhập; nút Áp dụng bị khoá khi sai. Test ngẫu nhiên
    (`tests/edit_random.rs`, 2.400 thao tác) khẳng định dữ liệu luôn hợp lệ sau mỗi bước và hoàn tác hết
    trả lại đúng từng byte.
83. **Chuỗi được sửa như văn bản thường** (tự escape bằng `edit::quote`): người dùng nghiệp vụ không phải
    nhớ ngoặc kép và `\"`; vẫn chuyển được sang nhập JSON thô.
84. **Phần tử mới bắt chước khoảng trắng của phần tử bên cạnh**: khoảng trắng sau dấu phẩy trước nó, hoặc
    sau dấu phẩy kế tiếp nếu là phần tử đầu; dấu hai chấm theo khoá đang chọn. Xoá bỏ kèm đúng một dấu
    phẩy (phía sau, hoặc phía trước nếu là phần tử cuối).
85. **Lưu dùng chung job công cụ (`Task::Save`) và `output::write_atomically`**; BOM UTF-8 của file gốc
    được ghi lại. Đóng cửa sổ / mở file khác khi còn thay đổi chưa lưu → hỏi Lưu / Không lưu / Huỷ (chặn
    đóng bằng `ViewportCommand::CancelClose`). Nén `.zip` nén file trên đĩa nên yêu cầu lưu trước.
86. **Nhúng phông Roboto / Roboto Mono thay phông mặc định của egui** (Ubuntu Light / Hack hiển thị
    dấu tiếng Việt kém). Không dùng Arial: phông có bản quyền của Microsoft, không được phân phối kèm
    repo công khai; đọc Arial từ `C:\Windows\Fonts` thì chỉ chạy trên Windows và giao diện khác nhau
    giữa các máy. Không dùng Montserrat: phông tiêu đề, chữ rộng, đọc dữ liệu dày kém. Roboto và
    Roboto Mono (SIL OFL 1.1) được tách bản tĩnh Regular từ bản variable bằng `fontTools` (157 KB +
    88 KB), có đủ ký tự tiếng Việt dựng sẵn (NFC) và `₫` (test khẳng định không cần phông dự phòng);
    phông mặc định của egui giữ phía sau để vẽ biểu tượng/emoji. Giới hạn: bản gốc Roboto không có
    dấu rời U+0302, U+0306, U+031B nên tiếng Việt dạng tổ hợp (NFD) hiển thị dấu sai; chuẩn hoá sang
    NFC khi hiển thị là hướng xử lý nếu gặp nhiều (chưa làm, YAGNI). Giấy phép OFL đi kèm
    theo yêu cầu (từ mục 95: nhúng trong exe, xem ở Trợ giúp → Giấy phép).
87. **Tìm chính xác bằng ngoặc kép (`"abc"`)**, theo thói quen của công cụ tìm kiếm, thay cho thêm ô
    tuỳ chọn: không đổi giao diện, gõ thường vẫn tìm chuỗi con như cũ. Cách làm: dùng lại bộ tìm byte
    nhanh (`memmem`) để lấy ứng viên, lọc bằng byte hai bên (`"…"` cho chuỗi/khoá, dấu phân cách cho
    số/literal), rồi mới xác minh bằng cấu trúc (`Navigator::entry_at`: span của khoá hoặc giá trị
    phải trùng đúng ứng viên) để loại trường hợp như `","` nằm giữa hai chuỗi. Không cần lập chỉ mục
    thêm; tìm hết 256 MiB không thấy mất 0,04 s, lần đầu xác minh trong mảng 20 triệu phần tử 0,3 s
    (lập checkpoint, được cache). `find_in_range` / `find_wrapping` dùng chung lõi
    `find_matching_*` với hàm `accept` (DRY).
88. **Tìm tất cả = bảng kết quả dưới cây, giới hạn 10.000 kết quả.** Lõi `Query::find_all` dùng lại
    bộ tìm ứng viên của #87, gửi từng kết quả qua callback (GUI đẩy vào `Arc<Mutex<Vec<Hit>>>` và rút
    ra mỗi frame, nên kết quả hiện dần; CLI `find` in thẳng ra stdout). Mỗi nút chỉ tính một lần:
    khớp trong khoá hoặc giá trị vô hướng thì nhảy tới cuối khoá/giá trị đó (chuỗi 100 MB có hàng
    triệu chỗ khớp chỉ tốn một lần định vị). Định vị dùng `Navigator::locator()`: giữ chuỗi nút cha
    của kết quả trước, kết quả sau chỉ lùi về tổ tiên chung rồi quét tiếp từ anh em vừa rời (không
    quét lại từ checkpoint, nên kết quả dày đặc trong mảng lớn tốn O(1) mỗi kết quả). Toàn bộ việc
    nằm trong hàm `accept` của một lượt `memmem` duy nhất (không khởi động lại bộ tìm sau mỗi kết
    quả). Hướng sâu hơn là ghi chỉ mục cho chuỗi rất dài trong `StructuralIndex` để mọi lần duyệt
    bỏ qua chúng tức thì; chưa làm vì đổi định dạng chỉ mục, trong khi `Locator` đã đủ cho tìm kiếm. Trước đó mỗi kết quả
    phải đi qua chuỗi 100 MB đứng trước ở cấp gốc, nên `Việt` trên file `mixed` 1 GiB không xong
    sau 100 s; sau khi sửa còn 1,2 s. Giới hạn 10.000 kết quả giữ RAM và bảng nhỏ; người dùng thu hẹp
    câu tìm thay vì cuộn danh sách triệu dòng (YAGNI). Kết quả không cập nhật theo bản sửa (offset
    đổi) mà bị xoá khi sửa hoặc mở file khác. Đường dẫn dài (cây lồng 100.000 cấp) chỉ hiện phần đuôi
    trong bảng; Copy danh sách vẫn ghi đủ.
89. **Không phân biệt hoa thường: nút `Aa` (Alt+C), mặc định tắt phân biệt** như ô tìm của trình
    duyệt; CLI `find -i` theo quy ước `grep` (mặc định phân biệt). So khớp theo Unicode bằng
    `matcher::Matcher`, không chuyển cả file về chữ thường (tốn RAM và làm lệch offset). Chỉ gộp
    cặp hoa/thường **cùng độ dài UTF-8** (`fold`), nên chỗ khớp luôn dài đúng bằng câu tìm: cơ chế
    khối gối nhau, xác minh khớp chính xác bằng span và `resume_after` giữ nguyên. Tốc độ: chọn một
    byte "neo" trong câu tìm có tập giá trị (qua các biến thể hoa/thường) ít gặp nhất theo bảng tần
    suất ước lượng cho JSON — thường là byte cuối của chữ có dấu (`ộ` = `E1 BB 99`, `Ộ` = `…98`)
    thay vì byte đầu `E1` rất phổ biến trong tiếng Việt —, tìm bằng `memchr2` rồi mới so cả câu.
    Quét hết 1 GiB không thấy: 0,08–0,14 s, ngang chế độ phân biệt. Ký tự đổi độ dài khi đổi hoa
    thường (`ẞ`/`ß`, `İ`, `K` Kelvin) chỉ khớp đúng như gõ — chấp nhận được (YAGNI).
90. **Bỏ dấu tiếng Việt: nút `Bỏ dấu` (Alt+D), CLI `find -a`, mặc định tắt.** Chế độ thứ ba của
    `Matcher` (`Loose`), độc lập với hoa thường (`Options { ignore_case, ignore_accents }`). Không
    dùng thư viện chuẩn hoá Unicode: `strip` tra bảng cho đúng 134 chữ có dấu tiếng Việt dựng sẵn
    (Latin-1, `ă đ ĩ ũ ơ ư`, khối U+1EA0–U+1EF9 theo cặp hoa/thường) và bỏ qua dấu rời
    U+0300–U+036F, nên khớp cả NFC lẫn NFD mà không biến đổi file. Vì `đ`→`d` và NFD dài hơn NFC,
    **chỗ khớp không còn dài bằng câu tìm**: `Matcher::find` trả `(vị trí, độ dài)`, các khối gối
    nhau `max_len - 1` byte (`max_len` = 8 byte mỗi ký tự câu tìm: ký tự ≤ 4 + tối đa 2 dấu rời), và
    xác minh khớp chính xác / `resume_after` dùng độ dài thật. Thuật toán: neo ở ký tự của câu tìm
    có ít byte đầu khả dĩ nhất (thường là phụ âm: `n` → `n`/`N`, tìm bằng `memchr2`), so ngược phần
    trước và so xuôi phần sau từng ký tự. Neo luôn ở đầu ký tự nên chỗ khớp tìm được là trái nhất.
    Câu tìm toàn nguyên âm (`a` có 5 byte đầu khả dĩ) quét bằng bảng tra 256 byte: chậm hơn
    (1,4 s / GiB) nhưng hiếm. Giữ `Folded` riêng cho chế độ chỉ bỏ hoa thường vì neo được giữa ký tự
    (byte cuối của chữ có dấu) nên nhanh hơn với câu tìm tiếng Việt. Chữ có dấu ngoài tiếng Việt
    (`ä`, `ç`, `ñ`) giữ nguyên (YAGNI; cũng giữ tập byte neo nhỏ).
91. **Phím tắt Alt+chữ không chèn chữ vào ô đang gõ.** egui gửi `Alt+C` kèm `Event::Text("c")`, nên
    bấm `Alt+C` (có từ v0.3.0) hay `Alt+D` lúc con trỏ ở ô tìm kiếm vừa bật tuỳ chọn vừa thêm chữ vào
    câu tìm. `shortcut()` bỏ các sự kiện `Text` của frame khi một phím tắt có Alt khớp (`AltGr` = Ctrl+Alt
    không khớp `matches_exact(ALT)` nên gõ ký tự bằng AltGr không bị ảnh hưởng).
92. **Xem dạng bảng + xuất CSV (`Ctrl+T`, CLI `csv`).** Lõi `table::Table` chỉ đọc qua `Navigator`:
    cột là hợp khoá của 1.000 phần tử đầu (tối đa 1.000 cột — khoá động như mã làm khoá sẽ sinh vô số
    cột), object lồng làm phẳng tới 4 cấp bằng ngăn xếp, không đệ quy. Không quét cả mảng để tìm đủ
    cột vì mảng hàng chục triệu phần tử mất nhiều giây chỉ để mở bảng; thay vào đó ghi rõ "cột lấy từ
    N phần tử đầu" (`table::warnings`, dùng chung GUI và CLI). CSV ghi dạng luồng qua
    `write_atomically` (file tạm rồi đổi tên), UTF-8 có BOM, CRLF, RFC 4180; chuỗi không có escape
    ghi thẳng từ dữ liệu không cấp phát. Khoá trùng: lấy lần đầu, như `get`. GUI dựng bảng và lập
    checkpoint ở luồng nền; **cuộn dọc tự làm theo chỉ số dòng `u64`** với thanh cuộn riêng
    (`Slider` theo `f64`), không dùng `ScrollArea` dọc vì toạ độ `f32` của egui chỉ chính xác tới ~16,7
    triệu px (~760.000 dòng) — mảng 71,5 triệu phần tử cuộn tới cuối vẫn đúng từng dòng. Mỗi frame
    chỉ đọc các dòng đang thấy (`rows_range`: một lần `nth_child` rồi duyệt tiếp), có cache theo dải
    dòng. Khi đang xem bảng, phím điều hướng đi theo dòng của bảng và chọn luôn phần tử trên cây.
    Bảng bị đóng ở mọi chỗ thay tài liệu (`forget_offsets`, cùng chỗ xoá kết quả tìm). Đã thử bỏ băm
    tên cột cho phần tử không phải object: không nhanh hơn đo được, bỏ (KISS).
93. **Thống kê trường (GUI "Thống kê", CLI `stats`).** Khác bảng (chỉ lấy mẫu 1.000 phần tử), thống
    kê **quét toàn bộ** mảng, vì mục đích là phát hiện bất thường (thiếu trường, `null`, kiểu lẫn)
    — mẫu đầu file thường "sạch". Dùng lại `table::flatten` nên tên trường khớp cột bảng/CSV. Giá trị
    phổ biến đếm bằng **Misra–Gries** với 256 bộ đếm mỗi trường: RAM cố định theo số trường dù
    mảng hàng chục triệu phần tử; ≤ 256 giá trị khác nhau thì đếm chính xác, nhiều hơn thì hiện
    `> 256` và số đếm là cận dưới (`≈`) — không dùng HyperLogLog để ước lượng số giá trị khác vì
    con số gần đúng ít giá trị cho người dùng (YAGNI). Chuỗi dài hơn 60 ký tự bị cắt trước khi đếm.
    Khoá trùng trong một phần tử chỉ đếm lần đầu (như bảng). "Có" chỉ tính phần tử có trường;
    `null` vẫn là "có". Kết quả ở panel dưới (cùng chỗ "Tìm tất cả") để xem song song với cây/bảng;
    khi đang xem bảng thì thống kê mảng của bảng, không phải dòng đang chọn. Đóng ở `forget_offsets`.
94. **Đa ngôn ngữ giao diện (Tiếng Việt, English, 한국어, 中文), kiểu gettext, không thêm crate.**
    Khoá dịch chính là chuỗi tiếng Việt trong mã: `t("…")` tra bảng, không có thì trả lại khoá;
    `tr!("… {0} …", a)` điền ô đánh số (định dạng `{:.2}` thì `format!` trước); `k("…")` đánh dấu
    khoá trong mảng `const`, dịch lúc dùng. Bảng dịch `i18n/catalog.rs` là `&[[&str; 4]]`, đặt
    trong jv-core để lỗi (`JvError`), cảnh báo bảng, thống kê cũng dịch được — `thiserror` bị bỏ,
    `Display` viết tay, lý do `&'static str` là khoá tiếng Việt dịch lúc hiển thị. Không dùng
    fluent/gettext thật: thêm phụ thuộc, file ngoài và bước build cho ~280 chuỗi (KISS).
    - **Ngôn ngữ là thread-local**, mặc định tiếng Việt; `Job::spawn` chuyển ngôn ngữ của luồng UI
      sang luồng nền nên thông báo job (CSV, nén…) cùng ngôn ngữ. Không dùng biến toàn cục để test
      chạy song song không giẫm nhau. **CLI giữ tiếng Việt** (không bao giờ đặt ngôn ngữ) theo yêu
      cầu; tên cột nội bộ `(giá trị)` không đổi, chỉ nhãn hiển thị/tiêu đề CSV qua `column_label()`.
    - **Test quét mã nguồn** jv-core/jv-gui: mọi chuỗi có chữ không phải ASCII, hoặc nằm trong
      `t(`/`tr!(`/`k(`, phải có trong bảng; chuỗi tiếng Việt ở GUI chưa bọc `t()` là lỗi; mục thừa
      trong bảng là lỗi; ô `{n}` phải khớp giữa các cột; cột ko phải có Hangul, zh phải có chữ Hán.
      Nhờ vậy thêm chuỗi mới mà quên dịch thì `cargo test` đỏ ngay (Fail Fast).
    - **Phông CJK nhúng bản rút gọn**: Noto Sans CJK SC cắt còn 635 ký tự dùng trong bản dịch
      (`tools/subset_cjk.py`, fonttools), 165 KiB thay vì ~16 MiB; đặt sau Roboto làm phông dự phòng.
      Đổi lại chữ Hán/Hàn *trong dữ liệu JSON* có thể hiện ô vuông — chấp nhận, vì app hướng tới dữ
      liệu tiếng Việt. Test kiểm mọi ký tự của mọi bản dịch có glyph trong Roboto hoặc bản rút gọn.
    - Lựa chọn lưu ở `settings.txt` (`lang=xx`) trong `%APPDATA%\c16an-json-viewer\` hoặc
      `~/.config/c16an-json-viewer/`; lỗi ghi chỉ báo ở dòng trạng thái. Dấu phân cách hàng nghìn
      theo ngôn ngữ (`.` tiếng Việt, `,` còn lại). Chọn ở **Xem → Ngôn ngữ / Language** (nhãn luôn
      kèm "Language" để người không đọc được ngôn ngữ hiện tại vẫn tìm thấy) và ô chọn ở màn hình chào.
    - Tài liệu: `README.en.md`, `README.ko.md`, `README.zh.md`; hướng dẫn nhanh bốn thứ tiếng
      (mục 95).
95. **Bản phát hành chỉ là một zip chứa đúng một file exe chạy độc lập.** Trước đây zip có thư mục
    kèm README, hướng dẫn, giấy phép, icon, và còn đăng thêm một exe rời — hai thứ để tải, dễ lạc
    file khi chép đi. Giờ mọi thứ nhúng vào exe: icon và phông (đã có), hướng dẫn nhanh theo ngôn
    ngữ (`assets/guide/{vi,en,ko,zh}.txt`, `include_str!`) và toàn văn giấy phép MIT + SIL OFL của
    Roboto / Noto Sans CJK, xem ở **Trợ giúp → Hướng dẫn sử dụng / Phím tắt / Giấy phép** (một cửa
    sổ, `HelpPage`). OFL cho phép kèm giấy phép "trong chương trình" miễn người dùng xem được dễ
    dàng, nên không cần file rời. README không đưa vào exe: dài, viết cho người phát triển, đã có
    trên GitHub. Hướng dẫn hiện bằng phông mono nên bản rút gọn CJK được cắt lại cả theo chữ của
    hướng dẫn (686 ký tự, 181 KiB); test glyph kiểm cả hướng dẫn. Dòng lệnh không có lệnh xem giấy
    phép (YAGNI).
96. **Thêm tiếng Pháp và Tây Ban Nha; độ dài chuỗi ở panel chi tiết.** Bảng dịch thành 6 cột
    `[vi, en, ko, zh, fr, es]`; test bắt buộc fr/es không để nguyên câu tiếng Việt và khớp chỗ trống
    `{n}`. Phân cách hàng nghìn: `.` cho tiếng Việt và Tây Ban Nha, khoảng trắng không ngắt (U+00A0,
    Roboto có sẵn) cho tiếng Pháp. Khoá `Sửa` dùng chung cho menu và nút nên chọn từ hợp cả hai
    (`Modifier` / `Editar`). Hướng dẫn nhúng thêm `assets/guide/{fr,es}.txt`, README thêm `.fr` / `.es`.
    - Khi chọn một chuỗi, panel chi tiết ghi **"Độ dài: N ký tự · M byte (UTF-8)"** của chuỗi đã
      giải mã escape — đúng nghĩa `LENGTH` / `LENGTHB` của Oracle, để đối chiếu độ dài cột khi nạp
      dữ liệu. `preview::string_length` đếm tại chỗ khi chuỗi không có escape (không cấp phát), có
      escape thì giải mã trước (`\u00e9` = 1 ký tự / 2 byte, cặp surrogate = 1 ký tự / 4 byte); kết
      quả nằm trong `Detail` nên chỉ tính một lần mỗi lần chọn, kể cả chuỗi 100 MB. Số, `true`… không
      hiện dòng này (độ dài của chúng không có ý nghĩa nghiệp vụ, YAGNI).
