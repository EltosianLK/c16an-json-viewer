# BENCHMARK

## M2 — `StructuralIndex::build` (đơn luồng, cache nóng)

**Máy:** container cloud Linux, 4 vCPU, 15 GiB RAM, Rust 1.97 `--release` (LTO thin, codegen-units=1).
**Cách đo:** `jv-cli gen <f> --size-mb N --shape S` → `cat f > /dev/null` (làm nóng page cache) →
`jv-cli index f` chạy 2–3 lần. "Peak RSS" đo bằng `getrusage` của tiến trình con.

| File | Hình dạng | Container | Thời gian | Tốc độ | RAM index | Peak RSS |
|---|---|---:|---:|---:|---:|---:|
| 1 GiB | wide  | 19.823.810  | 1,58–1,67 s | **615–647 MiB/s** | 605 MiB  | 1,6 GiB |
| 1 GiB | deep  | 34.144.881  | 1,83–1,95 s | **526–560 MiB/s** | 1,02 GiB | 2,0 GiB |
| 1 GiB | mixed | 17.989.893  | 1,51–1,60 s | **641–679 MiB/s** | 549 MiB  | 1,5 GiB |
| 5 GiB | wide  | 96.099.083  | 8,17–8,44 s | **607–626 MiB/s** | 2,86 GiB | 7,9 GiB |
| 5 GiB | deep  | 167.345.553 | 9,11–9,76 s | **525–562 MiB/s** | 4,99 GiB | 10,0 GiB |
| 5 GiB | mixed | 94.333.691  | 8,36–8,51 s | **601–612 MiB/s** | 2,81 GiB | 7,8 GiB |

Mục tiêu spec ≥ 500 MB/s: **đạt** ở cả 6 cấu hình.

### Ghi chú

- **Peak RSS = trang file đã mmap + RAM index.** Trang mmap là page cache dùng chung, kernel thu hồi
  được; phần thực sự cấp phát là cột "RAM index" (= 32 byte × container, đúng mục tiêu spec).
- Dữ liệu sinh ra **rất dày container** (wide: ~1 container/54 byte, deep: ~1/31 byte) để thử tải
  nặng; JSON thực tế thường thưa hơn nhiều → index nhỏ hơn và quét nhanh hơn.
- `deep` chậm nhất vì mỗi bản ghi lồng 9 cấp với key ngắn → chi phí push container chiếm ưu thế.
- File 1 GiB `wide` có ~79 triệu phần tử trong mảng gốc; `mixed` chứa một chuỗi đơn 100 MiB và chuỗi
  lồng 100.000 cấp.

### Tối ưu đã áp dụng ở M2 (đo trên 1 GiB, trước → sau)

1. Kiểm tra tiến độ/huỷ theo khối 64 MiB thay vì mỗi byte + bảng tra 256 byte cho ký tự cấu trúc:
   wide ~530 → ~615 MiB/s, mixed ~540 → ~640 MiB/s.
2. `string_end`: quét tuần tự 16 byte đầu trước khi gọi `memchr2` (chuỗi JSON thường ngắn): cải thiện
   nhỏ, nằm trong nhiễu đo.
3. Đã thử `Vec::with_capacity(len/30)` cho danh sách container: không cải thiện rõ → bỏ (KISS).

## M3 — Navigator / `jv-cli get` (file 1 GiB, cache nóng)

| Truy vấn | File | Tra cứu | Ghi chú |
|---|---|---:|---|
| `$[999]` | wide (79,3 tr phần tử) | < 1 ms | trang đầu, không cần checkpoint |
| `$[1000]`, `$[50000000]`, `$[79000000]` | wide | 1,29–1,43 s | lần đầu: lập checkpoint cho **79,3 triệu** con (~16 ns/con) |
| `$.data[60000000]` | mixed (~71 tr phần tử) | 1,21 s | như trên |
| `$.meta` | mixed | < 1 ms | |
| `$.deep.d[0].d[0].d` | mixed | 63 ms | phải lướt qua chuỗi `big_text` 100 MiB đứng trước (memchr) |
| `$.big_text` | mixed | 71 ms | giá trị 100 MiB |

Ước tính mảng 50 triệu phần tử: ~0,8 s cho lần bung đầu (mục tiêu M4 < 1 s) — sát ngưỡng, sẽ đo
lại trong M4 với TreeModel; checkpoint được cache nên các lần sau tức thì.

## M4 — TreeModel: bung mảng 50 triệu phần tử (release, trong bộ nhớ)

`cargo test --release -p jv-core --test tree_perf -- --ignored --nocapture`
Dữ liệu 490 MiB: 3/4 số, 1/4 object nhỏ `{"k":i}`; page = 1000.

| Thao tác | Thời gian |
|---|---:|
| Index | 856 ms |
| Bung gốc (50 nhóm `[0 … 999999]`…) | 0,01 ms |
| Bung nhóm cấp 1 (1000 nhóm) | 0,06 ms |
| **Bung trang cuối `[49999000 … 49999999]` lần đầu** (lập checkpoint 50 triệu con) | **646 ms** |
| Thu gọn + bung lại | < 0,01 ms |
| Bung trang khác (checkpoint đã cache) | 0,07 ms |
| `visible_rows` (3.051 dòng) | 0,01 ms |

Tiêu chí spec "bung mảng 50 triệu phần tử < 1 s lần đầu, tức thì các lần sau": **đạt**.
Bung gốc và các cấp nhóm không cần checkpoint; chỉ lần đầu mở một trang lá (không phải trang
đầu) mới phải duyệt toàn bộ container một lần.

## M5 — Tìm kiếm + reveal (cùng dữ liệu 50 triệu phần tử, 490 MiB)

| Thao tác | Thời gian |
|---|---:|
| Tìm `{"k":49999999}` (gần cuối, quét ~toàn bộ) | 85 ms (~5,8 GB/s) |
| `reveal` kết quả trên cây mới (gồm lập checkpoint 50 triệu con) | 590–703 ms |

## M6 — GUI (release, Xvfb + Mesa lavapipe, page cache nóng)

File `mixed.json` 1,00 GiB, 17.989.893 container, mảng `data` 71.559.563 phần tử.

| Thao tác | Thời gian |
|---|---:|
| Mở file → hiện cây gốc (index ở luồng nền, status "mở trong …") | 1,05–1,23 s |
| Tìm `"k":60000006` (offset 916 MB) | 120 ms |
| `warm_path` ở luồng nền (lập checkpoint 71,5 triệu con) | 922 ms |
| `reveal` trên luồng UI sau khi warm | 54 ms |
| Một frame khi có > 1 triệu dòng hiển thị (test headless, bản debug) | ~8 ms |

Ảnh chụp: `docs/gui-dieu-huong.png`, `docs/gui-tim-kiem.png`. Khi page cache nguội (đọc từ đĩa)
thời gian mở tăng theo tốc độ đĩa (đo được 6,5 s trên máy ảo này).

## Kiểm tra cấu trúc, thu gọn, định dạng đẹp (release, page cache nóng, máy ảo 4 nhân dùng chung)

| Thao tác | File | Thời gian | Tốc độ |
|---|---|---:|---:|
| `check` | `mixed` 1,00 GiB (116 triệu giá trị, sâu 100.001) | 2,83–3,38 s | 303–362 MiB/s |
| `check` | `wide` 256 MiB (32,7 triệu giá trị) | 0,67–0,79 s | 325–381 MiB/s |
| `compact` → stdout | `mixed` 1,00 GiB | 4,09–4,24 s | ~245 MiB/s |
| `compact` → stdout | `wide` 256 MiB | 1,12–1,53 s | 170–230 MiB/s |
| `pretty` (2 dấu cách) → file | `wide` 256 MiB → 393 MiB | 1,17–1,44 s | 180–220 MiB/s |

- `check` chậm hơn lập chỉ mục (~2 lần số lệnh máy theo callgrind: 540 triệu so với 250 triệu cho
  16 MiB) vì kiểm tra từng token: chuỗi, escape, UTF-8, số, literal, dấu phẩy, dấu hai chấm.
- Tối ưu đã làm (đo bằng callgrind): kiểm tra chuỗi một lượt thay vì hai, đường nhanh SWAR xét 8 byte
  một lần (byte UTF-8 có dấu cũng đi đường nhanh, UTF-8 kiểm tra một lần ở cuối chuỗi), không tạo
  sẵn đối tượng lỗi, bỏ qua `skip_ws` khi không có khoảng trắng: −20% số lệnh.
- `pretty` của file `mixed` ra 21,8 GB vì chuỗi lồng 100.000 cấp (thụt lề tăng theo bình phương độ sâu).
- Đúng đắn: đối chiếu ngẫu nhiên với `serde_json` trên 281.769 mẫu (JSON hợp lệ bị sửa ngẫu nhiên và
  ghép mảnh ngẫu nhiên): 0 khác biệt về hợp lệ/không hợp lệ; với mẫu hợp lệ, kết quả compact và
  pretty parse ra đúng giá trị gốc và `compact(pretty(x)) == compact(x)`. Bỏ qua 18.231 mẫu chứa
  `\uD800` lẻ hoặc số vượt `f64` (ngữ pháp đúng, `serde_json` từ chối vì lý do giá trị).

## Nén `.zip` (release, page cache nóng, máy ảo 4 nhân dùng chung)

| File | Kết quả | Thời gian | Tốc độ |
|---|---|---:|---:|
| `wide` 256 MiB | 38,6 MiB (15,1%) | 1,53 s | 167 MiB/s |
| `mixed` 1,00 GiB | 137,3 MiB (13,4%) | 5,31 s | 193 MiB/s |
| `wide` 256 MiB bằng `zip -9` (Info-ZIP, một luồng) | 37,8 MiB | 6,55 s | 39 MiB/s |
| `wide` 256 MiB bằng `zip -6` | 38,0 MiB | 4,12 s | 62 MiB/s |

- Nhanh hơn `zip -9` 4,3 lần, file lớn hơn 2,1% (một phần do khác thư viện Deflate, một phần do
  ranh giới khối). So với `flate2` một luồng cùng thư viện: lớn hơn < 1% (test tự động).
- Kiểm chứng: `unzip -t` "No errors detected", `zipfile.testzip()` của Python không lỗi; tên file,
  kích thước, thời gian sửa đổi đúng.

## Sửa và lưu (release, page cache nóng)

Xoá một phần tử giữa mảng gốc: áp bản vá (chép dữ liệu) + lập chỉ mục lại, rồi lưu ra file.

| File | Áp bản vá | Áp + lập lại chỉ mục | Lưu |
|---|---:|---:|---:|
| `mixed` 1,00 GiB | 0,84 s | 2,57 s | 0,52 s |
| `wide` 256 MiB | 0,18 s | 0,70 s | 0,27 s |

## Tìm tất cả (release, page cache nóng, giới hạn 10.000 kết quả)

| File | Câu tìm | Kết quả | Thời gian |
|---|---|---|---:|
| `mixed` 1,00 GiB | `zzz` (không có) | 0 | 0,12 s |
| `mixed` 1,00 GiB | `Việt` (chuỗi 100 MB + mảng `data`) | 10.000, còn nữa | 1,17 s |
| `mixed` 1,00 GiB | `"Việt Nam"` (chính xác) | 10.000, còn nữa | 0,11 s |
| `mixed` 1,00 GiB | `đáy` (đáy chuỗi lồng 100.000 cấp) | 1 | 0,30 s |
| `wide` 256 MiB | `Hà Nội` | 10.000, còn nữa | 0,30 s |
| `wide` 256 MiB | `"Hà Nội"` | 10.000, còn nữa | 0,01 s |
| `wide` 256 MiB | `,` (dấu phân cách, khớp ở mọi container) | 10.000, còn nữa | 0,09 s |

- Trước khi có `Navigator::locator()` (mỗi kết quả định vị lại từ gốc): `Việt` trên `mixed` 1 GiB
  **> 100 s** (bị ngắt), vì mỗi lần đều quét lại chuỗi 100 MB đứng trước ở cấp gốc.
- Lần tìm đầu trong mảng lớn tốn thêm thời gian lập checkpoint (lệnh `find` trên `mixed`: 1,17 s,
  gồm ~1 s lập checkpoint cho mảng `data`); checkpoint được cache cho các lần tìm và reveal sau.

## Không phân biệt hoa thường (`find` / `find -i`, release, page cache nóng)

| File | Câu tìm | Phân biệt | Không phân biệt (`-i`) |
|---|---|---:|---:|
| `wide` 256 MiB | `zzz` (không có) | 0,04 s | 0,03 s |
| `mixed` 1,00 GiB | `zzz` (không có) | 0,10 s | 0,08 s |
| `mixed` 1,00 GiB | `xyzw` (không có) | 0,13 s | 0,14 s |
| `wide` 256 MiB | `HÀ NỘI` | 0 kết quả, 0,03 s | 10.000, còn nữa, 0,32 s |
| `mixed` 1,00 GiB | `HÀ NỘI` | 0 kết quả, 0,11 s | 10.000, còn nữa, 1,27 s |
| `mixed` 1,00 GiB | `"việt nam"` (chính xác) | 0 kết quả, 0,10 s | 10.000, còn nữa, 1,32 s |
| `mixed` 1,00 GiB | `Việt` | 10.000, 1,11 s | 10.000, 1,33 s |

Thời gian chỉ tính phần tìm (không gồm lập chỉ mục). Lần đầu có kết quả trong mảng `data` gồm ~1 s
lập checkpoint (được cache).

## Bỏ dấu (`find -a`, release, page cache nóng, `mixed` 1,00 GiB)

| Câu tìm | Mặc định | `-i` | `-a` | `-i -a` |
|---|---:|---:|---:|---:|
| `zzz` (không có) | 0,11 s | 0,11 s | 0,08 s | 0,09 s |
| `HÀ NỘI` | 0 kết quả, 0,15 s | 10.000, 1,36 s | 0 kết quả, 0,40 s | 10.000, 1,34 s |
| `ha noi` | 0 kết quả, 0,14 s | 0 kết quả, 0,74 s | 0 kết quả, 0,16 s | 10.000, 1,33 s |
| `viet nam` | 0 kết quả, 0,14 s | 0 kết quả, 0,59 s | 0 kết quả, 0,62 s | 10.000, 1,63 s |
| `Đà Nẵng` (không có) | 0,18 s | 0,20 s | 0,84 s | 0,96 s |
| `aeiou` (toàn nguyên âm, không có) | | | | 1,42 s |

10.000 kết quả là giới hạn mặc định (còn nữa). Câu tìm toàn nguyên âm không neo được bằng `memchr`
nên quét bằng bảng tra (trước khi có bảng tra: 3,86 s).

## Xuất CSV (`csv`, release, page cache nóng)

| File | Mảng | Dòng × cột | Kết quả | Thời gian |
|---|---|---:|---:|---:|
| object 251 MiB (sinh bằng script) | `$.items`: object có `addr` lồng, mảng `tags` | 2.000.000 × 7 | 137 MiB CSV | 3,0–3,1 s (~84 MiB/s) |
| `mixed` 1,00 GiB | `$.data`: số, chuỗi, mảng, object xen kẽ | 71.559.563 × 3 | 983 MiB CSV | 12,6–13,8 s |

Thời gian gồm cả lập chỉ mục (~0,4 s / ~2 s). Theo callgrind, thời gian trải đều cho duyệt phần tử
(`ChildIter`), làm phẳng, kiểm tra UTF-8, băm tên cột và ghi đệm; không có điểm nghẽn đơn lẻ. GUI: mở
bảng `$.data` (lấy mẫu + lập checkpoint ở luồng nền) ~1 s; `End` tới dòng 71.559.562 tức thì.

## Thống kê trường (`stats`, release, page cache nóng)

| File | Mảng | Phần tử × trường | Thời gian |
|---|---|---:|---:|
| object 251 MiB (như trên) | `$.items` | 2.000.000 × 7 | 2,9 s |
| `mixed` 1,00 GiB | `$.data` | 71.559.563 × 1 (`(giá trị)`) | 11,8 s |

Gồm cả lập chỉ mục. Ngang xuất CSV: chi phí chính vẫn là duyệt phần tử và làm phẳng; đếm giá trị
phổ biến (băm chuỗi ≤ 60 ký tự, 256 bộ đếm mỗi trường) không thành điểm nghẽn. RAM thêm cố định
theo số trường, không theo số phần tử.
