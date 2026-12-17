<p align="center"><img src="docs/logo-c16an.png" alt="c16an" width="320"></p>

# c16an JSON Viewer — xem file JSON rất lớn (Rust)

**Tiếng Việt** · [English](README.en.md) · [한국어](README.ko.md) · [中文](README.zh.md) · [Français](README.fr.md) · [Español](README.es.md)

Ứng dụng desktop xem file JSON từ 1 GB đến 50 GB, kèm công cụ dòng lệnh. Thiết kế:

- File được **mmap**, không đọc toàn bộ vào RAM.
- **Index cấu trúc một lượt** chỉ lưu container (`{}`/`[]`), mỗi container 32 byte.
- **Cây lười**: chỉ duyệt con khi người dùng bung nút. Mảng/object lớn được chia thành **nhóm dải**
  `[0 … 999]` lồng nhiều cấp, nên bung mảng hàng chục triệu phần tử vẫn tức thì.
- **Cuộn ảo hoá**: chỉ vẽ các dòng đang thấy.
- **Tìm kiếm ở luồng nền**, tự bung tới đúng nút; **Tìm tất cả** liệt kê mọi kết quả (đường dẫn, dòng) vào bảng; copy đường dẫn JSONPath dùng được ngay với lệnh `get`.
- **Một file chạy duy nhất `c16an-json-viewer`** cho cả giao diện và dòng lệnh.
- **Ngôn ngữ giao diện**: Tiếng Việt, English, 한국어, 中文, Français, Español (menu **Xem → Ngôn ngữ / Language**).

![Màn hình chào](docs/gui-man-hinh-chao.png)
![Điều hướng cây](docs/gui-dieu-huong.png)
![Tìm kiếm và reveal](docs/gui-tim-kiem.png)
![Giao diện sáng](docs/gui-giao-dien-sang.png)

## Cấu trúc

| Crate | Vai trò |
|---|---|
| `crates/jv-core` | Toàn bộ logic, không phụ thuộc GUI: `source` (mmap, BOM), `scan`, `index` (StructuralIndex), `navigator` (duyệt con + checkpoint), `tree` (TreeModel, nhóm dải, reveal), `path` (JSONPath), `preview`, `search`, `i18n` (bản dịch). |
| `crates/jv-gui` | Binary `c16an-json-viewer`: không có lệnh → giao diện; `index`/`get`/`gen` → chế độ dòng lệnh. Lớp giao diện mỏng (eframe/egui): `job` (luồng nền), `document`, `app` (trạng thái), `command` (lệnh chung cho menu/phím tắt/nút), `theme` (màu c16an sáng/tối), `view` (bố cục, cây, chi tiết), `chrome` (menu, màn hình chào, bảng phím tắt), `settings` (ngôn ngữ đã chọn). |
| `crates/jv-cli` | Thư viện các lệnh `index`, `get`, `gen` (dùng chung) và binary `jv-cli` riêng cho dev/script. |

Các quyết định thiết kế ghi trong [`DECISIONS.md`](DECISIONS.md); số đo hiệu năng ghi trong
[`BENCHMARK.md`](BENCHMARK.md).

## Tải về

Bản Windows 64-bit dựng sẵn có ở trang **Releases** của repo (không cần cài đặt):
`c16an-JSON-Viewer-…-win64.zip`, bên trong chỉ có một file `c16an-json-viewer.exe` chạy độc lập. Giải nén
rồi chạy; hướng dẫn, giấy phép, biểu tượng và phông chữ đều đã nhúng sẵn trong exe (menu **Trợ giúp**).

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

### Ngôn ngữ

Giao diện có **Tiếng Việt, English, 한국어, 中文, Français, Español**. Chọn ở menu **Xem → Ngôn ngữ / Language** hoặc ô chọn trên
màn hình chào; đổi xong có hiệu lực ngay và được ghi nhớ cho lần sau (`%APPDATA%\c16an-json-viewer\settings.txt`
trên Windows, `~/.config/c16an-json-viewer/settings.txt` trên Linux). Dấu phân cách hàng nghìn là `.` với
tiếng Việt và Tây Ban Nha, dấu cách với tiếng Pháp, `,` với các ngôn ngữ khác. Chữ Hàn, chữ Hán dùng phông Noto Sans CJK (bản rút gọn) nhúng sẵn,
không cần cài thêm phông.

Dòng lệnh (`check`, `find`, `csv`…) luôn in thông báo bằng tiếng Việt.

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
| `Ctrl+Shift+F` | Tìm tất cả: liệt kê mọi kết quả vào bảng dưới cây |
| `Alt+C` | Bật / tắt phân biệt hoa thường khi tìm (nút **Aa**) |
| `Alt+D` | Bật / tắt bỏ dấu khi tìm (nút **Bỏ dấu**) |
| `F3` / `Shift+F3` (bảng Tìm tất cả đang mở) | Kết quả kế tiếp / trước đó trong bảng |
| `Ctrl+T` | Xem mảng đang chọn dạng bảng / về cây |
| `Ctrl+C` | Copy JSONPath của nút đang chọn |
| `F7` | Kiểm tra cấu trúc JSON (báo dòng, cột lỗi) |
| `F2` | Sửa giá trị nút đang chọn |
| `Insert` / `Delete` | Thêm phần tử phía sau / xoá nút đang chọn |
| `Ctrl+Z` / `Ctrl+Y` | Hoàn tác / làm lại |
| `Ctrl+S` / `Ctrl+Shift+S` | Lưu / Lưu thành… |
| `Ctrl +` / `Ctrl −` / `Ctrl+0` | Phóng to / thu nhỏ / cỡ mặc định |
| Nhấp chuột | Chọn dòng (bấm ở bất kỳ đâu trên dòng); nhấp mũi tên hoặc nhấp đúp để bung/thu |

Thanh menu:
- **Tệp**: Mở file…, Lưu, Lưu thành…, Thoát.
- **Sửa**: Hoàn tác, Làm lại, Sửa giá trị…, Đổi tên khoá…, Thêm phần tử phía sau…, Thêm phần tử
  vào cuối…, Xoá, Tìm…, Tìm tiếp, Tìm tất cả, Phân biệt hoa thường, Bỏ dấu, Copy đường dẫn, Copy giá trị.
- **Xem**: Xem dạng bảng / Về dạng cây (`Ctrl+T`), Thu gọn tất cả, giao diện tối/sáng (mặc định theo hệ điều hành), phóng to/thu nhỏ, Ngôn ngữ.
- **Công cụ**: Kiểm tra cấu trúc JSON (`F7`), Xuất bản thu gọn (compact)…, Xuất bản định dạng đẹp
  (pretty) với thụt lề 2 dấu cách, 4 dấu cách hoặc Tab, Xuất bảng ra CSV…, Thống kê trường của
  mảng, Nén thành file .zip.
- **Trợ giúp**: Hướng dẫn sử dụng (theo ngôn ngữ giao diện), Phím tắt, Giấy phép, mời tác giả ly cafe
  (mở trang MoMo).

Mục nào chưa dùng được, ví dụ khi chưa mở file, sẽ bị làm xám.

### Tìm kiếm

| Gõ vào ô tìm kiếm | Tìm thấy | Ví dụ |
|---|---|---|
| `KH0001` | mọi chỗ **chứa** chuỗi này (trong key, chuỗi, số…) | `KH0001`, `KH00012`, `"maKH0001x"` |
| `"KH0001"` (trong ngoặc kép) | chỉ khoá hoặc giá trị **đúng bằng** chuỗi này | `"KH0001"`; không khớp `KH00012` |
| `"300"` | số, chuỗi hoặc khoá đúng bằng 300 | `300`, `"300"`; không khớp `3000`, `-300` |
| `"true"`, `"null"` | giá trị `true` / `null` | |

**Hoa thường**: mặc định **không phân biệt**, đúng cả chữ có dấu: `hà nội` khớp `HÀ NỘI`, `Hà Nội`;
`đ` khớp `Đ`. Bấm nút **Aa** cạnh ô tìm kiếm (hoặc `Alt+C`) để bật phân biệt hoa thường; áp dụng cho
cả tìm thường, tìm chính xác và Tìm tất cả.

**Bỏ dấu**: bấm nút **Bỏ dấu** (hoặc `Alt+D`) để không phân biệt dấu tiếng Việt: `ha noi` khớp `Hà Nội`,
`HÀ NỘI`; `da nang` khớp `Đà Nẵng` (`d` khớp `đ`). Đúng cả chữ dựng sẵn lẫn chữ tổ hợp (NFC / NFD —
chữ gốc kèm dấu rời, hay gặp trong dữ liệu chép từ macOS hoặc Word). Gõ câu tìm có dấu cũng được:
`Hà Nội` khi bật bỏ dấu khớp như `ha noi`. Mặc định tắt.

`F3` tìm kết quả kế tiếp, hết file thì quay về đầu; dòng trạng thái ghi chế độ đang dùng, ví dụ
"(khớp chính xác, phân biệt hoa thường)".

**Tìm tất cả** (nút cạnh ô tìm kiếm hoặc `Ctrl+Shift+F`) mở bảng kết quả dưới cây: mỗi dòng ghi số dòng
trong file, đường dẫn JSONPath và giá trị xem trước; kết quả hiện dần trong khi đang tìm, bấm **Huỷ** để
dừng mà vẫn giữ kết quả đã có. Nhấp một dòng (hoặc `F3` / `Shift+F3`) để nhảy tới nút đó. Nhiều chỗ khớp
trong cùng một giá trị chỉ tính một lần. Tối đa 10.000 kết quả; nhiều hơn thì bảng báo "còn nữa, hãy thu
hẹp câu tìm" (ví dụ dùng ngoặc kép). **Copy danh sách** copy dạng TSV, dán thẳng vào Excel. Bảng tự đóng
khi sửa dữ liệu hoặc mở file khác.

Giao diện dùng phông **Roboto**, dữ liệu JSON dùng **Roboto Mono**, chữ Hàn/Hán của giao diện dùng bản rút gọn
**Noto Sans CJK**. Tất cả được nhúng sẵn trong chương trình (không phụ thuộc phông cài trên máy) và hiển
thị đủ dấu tiếng Việt.

Panel bên phải hiển thị đường dẫn, kiểu và kích thước của nút đang chọn; nếu là chuỗi thì có thêm
**độ dài** theo ký tự và theo byte UTF-8 của chuỗi đã giải mã (như `LENGTH` / `LENGTHB` của Oracle:
`"Hà Nội"` → 6 ký tự · 9 byte). Giá trị ≤ 1 MB được
pretty-print, giữ nguyên thứ tự khoá và cách viết số/chuỗi gốc; giá trị lớn hơn chỉ hiện 64 KB raw
đầu tiên. Nút **Copy giá trị** copy giá trị raw, tối
đa 16 MB.

### Xem dạng bảng và xuất CSV

Chọn một mảng (array) rồi bấm **Xem dạng bảng** ở panel chi tiết hoặc `Ctrl+T`: mỗi phần tử là một
dòng, bảng thay chỗ cây.
- **Cột** là các khoá của 1.000 phần tử đầu, theo thứ tự gặp; object lồng thành cột `addr.city` (tới 4
  cấp), mảng con nằm nguyên trong một ô (`["a","b"]`). Phần tử không phải object nằm ở cột
  `(giá trị)`. Khoá chỉ xuất hiện sau 1.000 phần tử đầu không có cột — bảng ghi rõ lưu ý này.
- Cuộn bằng bánh xe, thanh cuộn bên phải (kéo tới bất kỳ đâu, kể cả mảng hàng chục triệu phần tử) hoặc
  `↑` `↓` `PageUp` `PageDown` `Home` `End`. Nhấp một dòng để xem phần tử đó ở panel chi tiết; **Về cây**
  (`Ctrl+T`) thì cây đã chọn sẵn phần tử đó.
- **Xuất CSV…** ghi cả mảng ra file `.csv` ở luồng nền (có tiến độ, huỷ được): UTF-8 có BOM để Excel
  mở thẳng không lỗi tiếng Việt, phân cách dấu phẩy. Chuỗi ghi nội dung đã giải mã, `null` và khoá
  thiếu thành ô trống, số ghi nguyên văn. Excel chỉ mở được 1.048.575 dòng dữ liệu đầu; file vẫn ghi đủ.
  Lưu ý Excel tự đổi chuỗi toàn chữ số (`00123` → `123`) khi mở trực tiếp: muốn giữ số 0 đầu, dùng
  **Data → From Text/CSV** và đặt cột đó là Text.

### Thống kê trường

Chọn một mảng rồi bấm **Thống kê** (panel chi tiết, đầu bảng, hoặc **Công cụ → Thống kê trường của
mảng**): quét **toàn bộ** mảng ở luồng nền (có tiến độ, huỷ được), kết quả hiện ở panel dưới — mỗi
trường (cột làm phẳng như bảng) một dòng:
- **Có / Thiếu / Null**: số phần tử có trường, thiếu trường, giá trị `null`.
- **Kiểu**: tỉ lệ các kiểu giá trị; trường lẫn nhiều kiểu (vd. số lẫn chuỗi) được tô màu.
- **Nhỏ nhất / Lớn nhất** của số, **Độ dài** (ký tự) nhỏ nhất–lớn nhất của chuỗi.
- **Số giá trị khác** và 5 giá trị **phổ biến** nhất kèm số lần. Mỗi trường giữ tối đa 256 bộ đếm
  (RAM có giới hạn với mảng bao nhiêu phần tử cũng được): trường có hơn 256 giá trị khác nhau hiện
  `> 256`, số đếm phổ biến là cận dưới (`≈`).

**Copy bảng** copy dạng TSV, dán thẳng vào Excel.

### Kiểm tra cấu trúc, thu gọn và định dạng đẹp

Bộ lập chỉ mục chỉ kiểm tra khung ngoặc để mở file thật nhanh, nên file có lỗi nhỏ như `[1,,2]` vẫn
mở được. **Công cụ → Kiểm tra cấu trúc JSON** (`F7`) kiểm tra toàn bộ file theo đúng chuẩn RFC 8259:
ngoặc, dấu phẩy, dấu hai chấm, tên khoá phải trong ngoặc kép, chuỗi (ký tự điều khiển, escape,
UTF-8), số (`01`, `1.`, `1e` là sai) và `true`/`false`/`null`.

Khi gặp lỗi, cửa sổ **Lỗi cấu trúc JSON** hiện thông báo, dòng, cột, offset và đoạn văn bản quanh
lỗi có dấu `^` chỉ đúng chỗ sai; cây tự nhảy tới nút chứa lỗi (nút **Đến vị trí lỗi** để quay lại).
Lỗi hay gặp có gợi ý riêng: dấu phẩy thừa, khoá không có ngoặc kép, nháy đơn, chú thích `//`,
`NaN`/`Infinity`. File hỏng tới mức không mở được cũng hiện cửa sổ này.

**Xuất bản thu gọn / định dạng đẹp** kiểm tra và ghi file mới trong cùng một lượt. File được ghi vào
`<tên>.part` rồi mới đổi tên khi xong, nên nếu JSON sai, bị huỷ hay đầy đĩa thì không để lại file dở
dang. Không cho ghi đè lên chính file đang mở.

### Sửa và lưu

Chọn một nút trên cây rồi dùng các nút **Sửa / Đổi tên khoá / Thêm sau / Thêm vào cuối / Xoá** ở
panel bên phải, menu **Sửa** hoặc phím tắt (`F2`, `Insert`, `Delete`).

- Hộp thoại sửa kiểm tra giá trị ngay khi gõ: sai thì báo lỗi kèm dòng, cột và nút **Áp dụng** bị
  khoá, nên dữ liệu sau khi sửa luôn là JSON hợp lệ. `Ctrl+Enter` để áp dụng, `Esc` để huỷ.
- Giá trị chuỗi được sửa như **văn bản thường**: gõ `Nguyễn Văn "A"`, chương trình tự thêm ngoặc kép và
  escape. Bỏ chọn ô "Văn bản thường" để nhập JSON (số, `true`, `null`, mảng, object…).
- Chỉ phần được sửa thay đổi: thụt lề, thứ tự khoá, cách viết số của phần còn lại giữ nguyên; phần tử
  thêm mới bắt chước khoảng trắng của phần tử bên cạnh. Xoá phần tử tự bỏ dấu phẩy thừa.
- Thay đổi chỉ nằm trong RAM. Tiêu đề cửa sổ có dấu `●` khi còn thay đổi chưa lưu; `Ctrl+Z` /
  `Ctrl+Y` hoàn tác / làm lại không giới hạn số bước. Đóng cửa sổ hoặc mở file khác khi chưa lưu thì
  chương trình hỏi **Lưu / Không lưu / Huỷ**.
- **Lưu** (`Ctrl+S`) ghi đè file đang mở, **Lưu thành…** (`Ctrl+Shift+S`) ghi ra file khác. File được
  ghi qua file tạm rồi mới thay file cũ, nên lỗi giữa chừng (đầy đĩa…) không làm hỏng file gốc. BOM
  UTF-8 của file gốc được giữ lại.
- Mỗi lần sửa, chương trình lập chỉ mục lại toàn bộ dữ liệu ở luồng nền rồi giữ nguyên các nút đang
  bung và chọn đúng chỗ vừa sửa: tức thì với file nhỏ, ~0,7 s với file 256 MiB, ~2,6 s với file 1 GiB.
- Giá trị lớn hơn 1 MB không sửa trực tiếp trong hộp thoại được (vẫn xoá được).

### Nén thành file .zip

**Công cụ → Nén thành file .zip** nén file đang mở thành file `.zip` nằm cạnh file gốc, cùng tên
nhưng đổi đuôi: `Báo cáo T12.json` → `Báo cáo T12.zip` (file đuôi khác thì thêm `.zip`: `a.txt` →
`a.txt.zip`). Nếu file `.zip` đã có, chương trình hỏi trước khi ghi đè. Nếu file đang có thay đổi chưa
lưu, cần lưu trước khi nén.

- Bên trong là đúng file gốc: tên file giữ nguyên (kể cả tiếng Việt có dấu), từng byte giữ nguyên
  (kể cả BOM), thời gian sửa đổi giữ nguyên. File JSON sai cấu trúc vẫn nén được.
- Nén Deflate mức tối đa (9), chuẩn ZIP thông dụng: giải nén được bằng Windows Explorer, 7-Zip,
  WinRAR, `unzip`. File từ 4 GB trở lên tự dùng Zip64.
- Nén song song trên mọi nhân CPU: file JSON 1 GiB còn ~137 MiB (13%) trong ~5 s, nhanh hơn `zip -9`
  khoảng 4 lần với dung lượng chỉ lớn hơn ~2%.

## Dùng dòng lệnh

Cùng file `c16an-json-viewer`, thêm lệnh ở tham số đầu tiên. Binary `jv-cli` nhận đúng các lệnh
này.

```bash
# Sinh dữ liệu test: wide = mảng rất rộng; deep = lồng sâu; mixed = trộn,
# có chuỗi 100 MB, chuỗi lồng 100.000 cấp và tiếng Việt
c16an-json-viewer gen data.json --size-mb 1024 --shape mixed

# Lập chỉ mục và in thống kê: kích thước, số container, thời gian, MB/s, RAM index
c16an-json-viewer index data.json

# Kiểm tra cấu trúc JSON chặt chẽ; sai thì in dòng, cột và chỉ đúng chỗ lỗi, mã thoát 1
c16an-json-viewer check data.json

# Thu gọn / định dạng đẹp: có -o thì ghi file (an toàn qua file tạm), không có thì in ra stdout
c16an-json-viewer compact data.json -o data.min.json
c16an-json-viewer pretty data.json -o data.pretty.json            # thụt lề 2 dấu cách
c16an-json-viewer pretty data.json --indent 4 > data.pretty.json
c16an-json-viewer pretty data.json --tab -o data.pretty.json

# Nén thành .zip cạnh file gốc (data.json → data.zip), giữ tên file; -o để chọn nơi lưu khác
c16an-json-viewer zip data.json
c16an-json-viewer zip data.json -o D:\gui-di\data.zip

# Tìm tất cả: mỗi kết quả một dòng TSV "dòng<TAB>đường dẫn<TAB>xem trước"; tổng kết in ra stderr
c16an-json-viewer find data.json KH0001                  # chứa chuỗi
c16an-json-viewer find data.json '"KH0001"' --limit 100  # khớp chính xác, tối đa 100 kết quả
c16an-json-viewer find -i data.json 'hà nội'             # không phân biệt hoa thường
c16an-json-viewer find -i -a data.json 'ha noi'          # và bỏ dấu (khớp "Hà Nội", NFC lẫn NFD)

# Xuất một mảng ra CSV (UTF-8 có BOM, mở thẳng bằng Excel); mặc định data.csv cạnh file gốc
c16an-json-viewer csv data.json '$.items'
c16an-json-viewer csv data.json '$' -o D:\gui-di\bang.csv     # mảng ở gốc

# Thống kê trường của một mảng: bảng TSV ra stdout, tổng kết ra stderr
c16an-json-viewer stats data.json '$.items' > thong_ke.tsv

# In giá trị raw theo JSONPath (dán được đường dẫn copy từ GUI)
c16an-json-viewer get data.json '$.data[60000006].k'
c16an-json-viewer get data.json "\$.meta['ghi_chú']"
```

Ví dụ lỗi của `check`:

```text
Lỗi: JSON không hợp lệ tại offset 96: số không được có chữ số 0 thừa ở đầu
  tại dòng 4, cột 29 (offset 96)
  │     {"mã": "KH02", "số dư": 01}
  │                             ^
```

Khi có lỗi, chương trình in thông báo kèm dòng, cột và offset (nếu có) và trả mã thoát khác 0. Muốn mở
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
| Kiểm tra cấu trúc chặt chẽ (`check`), 1 GiB | 2,8–3,4 s (300–380 MiB/s) |
| Thu gọn 1 GiB / định dạng đẹp 256 MiB | 4,1 s / 1,2–1,4 s |
| Nén `.zip` 1 GiB (Deflate 9, 4 nhân) | 5,3 s, còn 13,4% |
| Áp dụng một lần sửa / lưu, file 1 GiB | ~2,6 s / ~0,5 s |
| Xuất CSV mảng 2 triệu object (251 MiB) / 71,5 triệu phần tử (924 MiB) | 3,0 s / 12,6–13,8 s |
| Thống kê trường cùng hai mảng trên | 2,9 s / 11,8 s |

## Giới hạn đã biết

- **File không được sửa khi đang mở.** File được ánh xạ bằng `mmap`. Nếu tiến trình khác sửa hoặc
  cắt ngắn file trong lúc đang xem, dữ liệu hiển thị có thể sai, thậm chí tiến trình có thể nhận
  `SIGBUS`. Đây là lý do duy nhất có `unsafe` trong mã nguồn (`crates/jv-core/src/source.rs`, kèm ghi
  chú `// SAFETY:`).
- **Index không kiểm tra đầy đủ ngữ pháp JSON**, để đạt tốc độ. Ví dụ `{"a" 1}` vẫn lập chỉ mục
  được. Lỗi cấu trúc như ngoặc không khớp, chuỗi không đóng hay dữ liệu thừa vẫn được báo kèm offset.
  Lỗi cú pháp cục bộ được Navigator báo khi bung tới nút chứa lỗi. Dùng **Công cụ → Kiểm tra cấu trúc JSON**
  (`F7`) hoặc lệnh `check` để kiểm tra đầy đủ.
- **RAM index = 32 byte × số container.** JSON dày container có thể cần index lớn, ví dụ 5 GB
  dạng `deep` cần ~5 GB RAM index. Mảng chỉ chứa số hoặc chuỗi tốn rất ít.
- **Lần đầu bung một trang sâu trong mảng lớn** phải duyệt toàn bộ container đó một lần để lập
  checkpoint, mất khoảng 0,6–0,9 s cho 50–70 triệu phần tử. Kết quả được cache nên các lần sau tức thì.
- **Tìm kiếm** áp dụng trên cả key lẫn value. Không phân biệt hoa thường chỉ gộp các cặp chữ hoa/thường
  cùng độ dài UTF-8 (đủ cho tiếng Việt và mọi chữ Latin thông dụng); vài ký tự hiếm như `ẞ`, `İ`, dấu
  Kelvin `K` chỉ khớp đúng như gõ. Bỏ dấu chỉ áp dụng cho chữ tiếng Việt (`ä`, `ç`, `ñ` giữ nguyên) và
  tối đa hai dấu rời sau mỗi chữ. Tìm thường là so khớp byte thô theo
  dạng đã escape trong file (ví dụ `\"`), không theo chuỗi đã decode. Tìm chính xác (`"…"`) tự escape
  `"` và `\` trong câu tìm, nhưng chuỗi trong file viết bằng mã `\u00e9` thay cho `é` sẽ không khớp.
- **Key trùng trong object**: mỗi key hiển thị như một dòng riêng; lệnh `get` và JSONPath lấy key
  xuất hiện đầu tiên. Đổi tên khoá hay thêm phần tử không kiểm tra trùng khoá.
- **Sửa file lớn tốn RAM**: lần sửa đầu tiên chép toàn bộ dữ liệu vào RAM (file 1 GB cần thêm ~1 GB,
  lúc áp dụng thay đổi tạm thời ~2 GB). Mỗi lần sửa lập chỉ mục lại toàn bộ (~2,6 s với 1 GiB).
- **Chữ tiếng Việt dạng tổ hợp (NFD)**, tức chữ cái + dấu rời (hay gặp ở file tạo trên macOS), có
  thể hiển thị dấu ^, ˘ và móc của ơ/ư sai chỗ: phông Roboto không có các dấu rời này. Dữ liệu vẫn
  giữ nguyên; dạng thường gặp (dựng sẵn, NFC) hiển thị đầy đủ.
- **Phông CJK là bản rút gọn**, chỉ có các chữ dùng trong bản dịch giao diện, nên chữ Hán, Nhật, Hàn *nằm trong dữ
  liệu JSON* có thể hiện thành ô vuông. Dữ liệu vẫn giữ nguyên.
- **Chỉ hỗ trợ UTF-8.** UTF-8 không hợp lệ trong chuỗi được hiển thị lossy (`�`), không gây lỗi
  khi xem; lệnh kiểm tra cấu trúc báo đó là lỗi.
- **Định dạng đẹp file lồng rất sâu làm file phình lớn**: mỗi dòng thụt lề theo độ sâu, nên chuỗi
  lồng 100.000 cấp tạo ra ~20 GB thụt lề. Dữ liệu thông thường (sâu vài chục cấp) tăng khoảng 1,5 lần.
- **Kiểm tra cấu trúc theo ngữ pháp, không theo giá trị**: số rất lớn như `1e999` hợp lệ (không giới
  hạn theo `f64`); `\uD800` đứng lẻ hợp lệ về ngữ pháp nên không bị báo lỗi. Thu gọn/định dạng đẹp
  giữ nguyên cách viết gốc của số và chuỗi (`1.50` vẫn là `1.50`, `\u00e9` không bị đổi thành `é`).
- Index chạy đơn luồng, không SIMD. Hướng tối ưu thêm: quét SIMD và lập chỉ mục song song nhiều luồng.

## Tiêu chí nghiệm thu

- [x] Mở file 1 GB thấy cây gốc trong < 3 s (đo được 1,05–1,23 s); UI không đơ vì index chạy ở luồng nền.
- [x] Index ≥ 500 MB/s đơn luồng khi cache nóng (đo được 525–679 MiB/s).
- [x] Bung mảng 50 triệu phần tử < 1 s lần đầu (646 ms), tức thì các lần sau.
- [x] Cuộn mượt khi có > 1 triệu dòng hiển thị (test `million_visible_rows_render_only_viewport`).
- [x] Tìm kiếm tìm ra và tự bung tới đúng nút (test headless và kiểm tra trên GUI thật với file 1 GB).
- [x] Copy path cho ra JSONPath dùng được với lệnh `get` (test `get_roundtrip` chạy với mọi nút).
- [x] Toàn bộ case mục 6 có test và pass; proptest Navigator ↔ serde_json chạy 1.000 case.
- [x] Kiểm tra cấu trúc khớp `serde_json` trên 281.769 mẫu JSON gần đúng / hỏng ngẫu nhiên
      (0 khác biệt); compact và pretty giữ nguyên giá trị.
- [x] Clippy và fmt sạch; README có hướng dẫn build, cách dùng và giới hạn đã biết.

## Phát triển và phát hành

- Mỗi lần push lên `main` hoặc mở pull request, GitHub Actions chạy `cargo fmt --check`, `clippy` và
  `cargo test` trên Linux và Windows (`.github/workflows/ci.yml`).
- Phát hành: tạo tag dạng `v0.4.0` rồi push tag (`git tag v0.4.0 && git push origin v0.4.0`).
  Workflow `release.yml` build bản Windows, nén riêng file exe thành zip và đính vào trang Releases.
  Hướng dẫn nhanh nằm ở `assets/guide/{vi,en,ko,zh}.txt`, được nhúng vào exe lúc build.

## Ủng hộ tác giả

Nếu c16an JSON Viewer giúp ích cho bạn, mời tác giả một ly cafe ☕ qua MoMo:
**[me.momo.vn/1WfbFntmimCvCvtR](https://me.momo.vn/1WfbFntmimCvCvtR)** — hoặc trong ứng dụng chọn
**Trợ giúp → Mời tác giả ly cafe**.

## Giấy phép

MIT — xem [`LICENSE`](LICENSE).

Phông chữ nhúng trong ứng dụng: Roboto và Roboto Mono (© The Roboto Project Authors), bản rút gọn Noto
Sans CJK SC (© Adobe), giấy phép SIL Open Font License 1.1 — xem [`assets/fonts/OFL.txt`](assets/fonts/OFL.txt)
và [`assets/fonts/OFL-NotoSansCJK.txt`](assets/fonts/OFL-NotoSansCJK.txt) (toàn văn cũng xem được
trong ứng dụng: **Trợ giúp → Giấy phép**).
