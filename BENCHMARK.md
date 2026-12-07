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
