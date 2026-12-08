<p align="center"><img src="docs/logo-c16an.png" alt="c16an" width="320"></p>

# c16an JSON Viewer — xem file JSON rất lớn (Rust)

Ứng dụng desktop xem file JSON từ 1 GB đến 50 GB, kèm công cụ dòng lệnh. Thiết kế:

- File được **mmap**, không đọc toàn bộ vào RAM.
- **Index cấu trúc một lượt** chỉ lưu container (`{}`/`[]`), mỗi container 32 byte.
- **Cây lười**: chỉ duyệt con khi người dùng bung nút. Mảng/object lớn được chia thành **nhóm dải**
  `[0 … 999]` lồng nhiều cấp, nên bung mảng hàng chục triệu phần tử vẫn tức thì.
- **Cuộn ảo hoá**: chỉ vẽ các dòng đang thấy.
- **Tìm kiếm ở luồng nền**, tự bung tới đúng nút; copy đường dẫn JSONPath dùng được ngay với lệnh `get`.
- **Một file chạy duy nhất `c16an-json-viewer`** cho cả giao diện và dòng lệnh.

![Màn hình chào](docs/gui-man-hinh-chao.png)
![Điều hướng cây](docs/gui-dieu-huong.png)
![Tìm kiếm và reveal](docs/gui-tim-kiem.png)
![Giao diện sáng](docs/gui-giao-dien-sang.png)

## Cấu trúc

| Crate | Vai trò |
|---|---|
| `crates/jv-core` | Toàn bộ logic, không phụ thuộc GUI: `source` (mmap, BOM), `scan`, `index` (StructuralIndex), `navigator` (duyệt con + checkpoint), `tree` (TreeModel, nhóm dải, reveal), `path` (JSONPath), `preview`, `search`. |
| `crates/jv-gui` | Binary `c16an-json-viewer`: không có lệnh → giao diện; `index`/`get`/`gen` → chế độ dòng lệnh. Lớp giao diện mỏng (eframe/egui): `job` (luồng nền), `document`, `app` (trạng thái), `command` (lệnh chung cho menu/phím tắt/nút), `theme` (màu c16an sáng/tối), `view` (bố cục, cây, chi tiết), `chrome` (menu, màn hình chào, bảng phím tắt). |
| `crates/jv-cli` | Thư viện các lệnh `index`, `get`, `gen` (dùng chung) và binary `jv-cli` riêng cho dev/script. |

Các quyết định thiết kế ghi trong [`DECISIONS.md`](DECISIONS.md); số đo hiệu năng ghi trong
[`BENCHMARK.md`](BENCHMARK.md).

## Tải về

Bản Windows 64-bit dựng sẵn có ở trang **Releases** của repo: tải `c16an-JSON-Viewer-…-win64.zip`,
giải nén rồi chạy `c16an-json-viewer.exe` (không cần cài đặt).

## Build

Yêu cầu: Rust ≥ 1.95 (bản tối thiểu mà egui 0.38 cần; đã kiểm thử với 1.97).

```bash
cargo build --release
# binary chính: target/release/c16an-json-viewer (giao diện + dòng lệnh)
# kèm target/release/jv-cli (chỉ dòng lệnh)
```

**Windows:** build trực tiếp bằng `cargo build --release` trên Windows, hoặc build chéo từ Linux:

```bash
rustup target add x86_64-pc-windows-gnu && sudo apt install gcc-mingw-w64-x86-64
cargo build --release --target x86_64-pc-windows-gnu
```

File `c16an-json-viewer.exe` chỉ cần các DLL có sẵn của Windows 10/11; GUI dùng DirectX 12 hoặc
Vulkan. Đây là ứng dụng console để chế độ dòng lệnh in kết quả, chuyển hướng `>` và trả mã thoát
đúng. Khi nhấp đúp mở giao diện, cửa sổ console Windows tự tạo được đóng ngay (có thể chớp rất nhanh).

**Linux:** GUI dùng renderer wgpu nên lúc chạy cần `libxkbcommon-x11` và driver Vulkan hoặc OpenGL.
Ví dụ trên Debian/Ubuntu: `sudo apt install libxkbcommon-x11-0 mesa-vulkan-drivers`.
Hộp thoại mở file (rfd) dùng xdg-desktop-portal, không có thì dùng `zenity`. Nếu thiếu cả hai, vẫn
mở được file bằng kéo-thả hoặc truyền đường dẫn qua dòng lệnh.

Kiểm tra chất lượng:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                   # unit + proptest + test GUI headless
cargo test --release -- --ignored --nocapture   # test nặng: file sparse > 4 GB, mảng 50 triệu phần tử
```

## Dùng GUI

```bash
c16an-json-viewer [file.json]
```

Có thể mở file bằng nút **Mở file…** trên màn hình chào, menu **Tệp → Mở file…**, `Ctrl+O`, hoặc
kéo-thả file vào cửa sổ (khi kéo qua sẽ hiện khung "Thả file để mở"). Trong lúc lập chỉ
mục, thanh tiến độ hiển thị %, MB/s và có nút huỷ; cửa sổ vẫn phản hồi bình thường. Nếu mở file mới
khi file cũ đang được lập chỉ mục, job cũ tự huỷ.

| Phím | Tác dụng |
|---|---|
| `↑` / `↓` | Chọn dòng trên / dưới |
| `→` / `Enter` | Bung nút (đã bung thì nhảy vào con đầu) |
| `←` | Thu nút (đã thu thì nhảy về cha) |
| `PageUp` / `PageDown` | Nhảy 20 dòng |
| `Home` / `End` | Dòng đầu / dòng cuối |
| `Ctrl+O` | Mở file |
| `Ctrl+F` | Đưa con trỏ vào ô tìm kiếm (`Enter` để tìm) |
| `F3` | Tìm tiếp; hết file thì quay vòng về đầu |
| `Ctrl+C` | Copy JSONPath của nút đang chọn |
| `Ctrl +` / `Ctrl −` / `Ctrl+0` | Phóng to / thu nhỏ / cỡ mặc định |
| Nhấp chuột | Chọn dòng (bấm ở bất kỳ đâu trên dòng); nhấp mũi tên hoặc nhấp đúp để bung/thu |

Thanh menu:
- **Tệp**: Mở file…, Thoát.
- **Sửa**: Tìm…, Tìm tiếp, Copy đường dẫn, Copy giá trị.
- **Xem**: Thu gọn tất cả, giao diện tối/sáng (mặc định theo hệ điều hành), phóng to/thu nhỏ.
- **Trợ giúp**: bảng phím tắt, mời tác giả ly cafe (mở trang MoMo).

Mục nào chưa dùng được, ví dụ khi chưa mở file, sẽ bị làm xám.

Panel bên phải hiển thị đường dẫn, kiểu và kích thước của nút đang chọn. Giá trị ≤ 1 MB được
pretty-print; giá trị lớn hơn chỉ hiện 64 KB raw đầu tiên. Nút **Copy giá trị** copy giá trị raw, tối
đa 16 MB.

## Dùng dòng lệnh

Cùng file `c16an-json-viewer`, thêm lệnh ở tham số đầu tiên. Binary `jv-cli` nhận đúng các lệnh
này.

```bash
# Sinh dữ liệu test: wide = mảng rất rộng; deep = lồng sâu; mixed = trộn,
# có chuỗi 100 MB, chuỗi lồng 100.000 cấp và tiếng Việt
c16an-json-viewer gen data.json --size-mb 1024 --shape mixed

# Lập chỉ mục và in thống kê: kích thước, số container, thời gian, MB/s, RAM index
c16an-json-viewer index data.json

# In giá trị raw theo JSONPath (dán được đường dẫn copy từ GUI)
c16an-json-viewer get data.json '$.data[60000006].k'
c16an-json-viewer get data.json "\$.meta['ghi_chú']"
```

Khi có lỗi, chương trình in một dòng thông báo kèm offset (nếu có) và trả mã thoát khác 0. Muốn mở
giao diện với một file tên trùng tên lệnh (ví dụ file tên `get`), ghi kèm thư mục: `./get`.

Cú pháp đường dẫn: `$`, `.key` (định danh ASCII), `['key bất kỳ']` (escape `\'` và `\\`),
`[chỉ số]`. GUI luôn sinh đường dẫn ở dạng `$.a['x y'][3]`.

## Hiệu năng (tóm tắt, xem chi tiết ở `BENCHMARK.md`)

| Tiêu chí | Kết quả |
|---|---|
| Index đơn luồng (cache nóng), 1 GB và 5 GB, 3 hình dạng | 525–679 MiB/s |
| Mở file 1 GB đến khi hiện cây gốc | 1,05–1,23 s |
| Bung mảng 50 triệu phần tử: lần đầu / các lần sau | 646 ms / < 0,1 ms |
| Tìm kiếm 1 GB và reveal (lập checkpoint chạy ở luồng nền) | 120 ms tìm + 0,9 s nền; UI chỉ tốn 54 ms |
| Một frame khi có > 1 triệu dòng hiển thị | ~8 ms (bản debug) |

## Giới hạn đã biết

- **File không được sửa khi đang mở.** File được ánh xạ bằng `mmap`. Nếu tiến trình khác sửa hoặc
  cắt ngắn file trong lúc đang xem, dữ liệu hiển thị có thể sai, thậm chí tiến trình có thể nhận
  `SIGBUS`. Đây là lý do duy nhất có `unsafe` trong mã nguồn (`crates/jv-core/src/source.rs`, kèm ghi
  chú `// SAFETY:`).
- **Index không kiểm tra đầy đủ ngữ pháp JSON**, để đạt tốc độ. Ví dụ `{"a" 1}` vẫn lập chỉ mục
  được. Lỗi cấu trúc như ngoặc không khớp, chuỗi không đóng hay dữ liệu thừa vẫn được báo kèm offset.
  Lỗi cú pháp cục bộ được Navigator báo khi bung tới nút chứa lỗi.
- **RAM index = 32 byte × số container.** JSON dày container có thể cần index lớn, ví dụ 5 GB
  dạng `deep` cần ~5 GB RAM index. Mảng chỉ chứa số hoặc chuỗi tốn rất ít.
- **Lần đầu bung một trang sâu trong mảng lớn** phải duyệt toàn bộ container đó một lần để lập
  checkpoint, mất khoảng 0,6–0,9 s cho 50–70 triệu phần tử. Kết quả được cache nên các lần sau tức thì.
- **Tìm kiếm là so khớp byte thô, phân biệt hoa thường**, áp dụng trên cả key lẫn value. Tìm theo
  dạng đã escape trong file, ví dụ `\"` hay `é`, không theo chuỗi đã decode.
- **Key trùng trong object**: mỗi key hiển thị như một dòng riêng; lệnh `get` và JSONPath lấy key
  xuất hiện đầu tiên.
- **Chỉ hỗ trợ UTF-8.** UTF-8 không hợp lệ trong chuỗi được hiển thị lossy (`�`), không gây lỗi.
- Index chạy đơn luồng, không SIMD. Hướng tối ưu thêm: quét SIMD và lập chỉ mục song song nhiều luồng.

## Tiêu chí nghiệm thu

- [x] Mở file 1 GB thấy cây gốc trong < 3 s (đo được 1,05–1,23 s); UI không đơ vì index chạy ở luồng nền.
- [x] Index ≥ 500 MB/s đơn luồng khi cache nóng (đo được 525–679 MiB/s).
- [x] Bung mảng 50 triệu phần tử < 1 s lần đầu (646 ms), tức thì các lần sau.
- [x] Cuộn mượt khi có > 1 triệu dòng hiển thị (test `million_visible_rows_render_only_viewport`).
- [x] Tìm kiếm tìm ra và tự bung tới đúng nút (test headless và kiểm tra trên GUI thật với file 1 GB).
- [x] Copy path cho ra JSONPath dùng được với lệnh `get` (test `get_roundtrip` chạy với mọi nút).
- [x] Toàn bộ case mục 6 có test và pass; proptest Navigator ↔ serde_json chạy 1.000 case.
- [x] Clippy và fmt sạch; README có hướng dẫn build, cách dùng và giới hạn đã biết.

## Phát triển và phát hành

- Mỗi lần push lên `main` hoặc mở pull request, GitHub Actions chạy `cargo fmt --check`, `clippy` và
  `cargo test` trên Linux và Windows (`.github/workflows/ci.yml`).
- Phát hành: tạo tag dạng `v0.1.0` rồi push tag (`git tag v0.1.0 && git push origin v0.1.0`).
  Workflow `release.yml` build bản Windows, đóng gói zip (exe, icon, README, LICENSE,
  `packaging/HUONG_DAN.txt`) và đính vào trang Releases.

## Ủng hộ tác giả

Nếu c16an JSON Viewer giúp ích cho bạn, mời tác giả một ly cafe ☕ qua MoMo:
**[me.momo.vn/1WfbFntmimCvCvtR](https://me.momo.vn/1WfbFntmimCvCvtR)** — hoặc trong ứng dụng chọn
**Trợ giúp → Mời tác giả ly cafe**.

## Giấy phép

MIT — xem [`LICENSE`](LICENSE).
