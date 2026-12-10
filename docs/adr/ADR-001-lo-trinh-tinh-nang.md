# ADR-001: Lộ trình tính năng sau v0.3.0

**Trạng thái:** Chấp nhận (09/12/2026)
**Ngày:** 09/12/2026

## Bối cảnh

v0.3.0 đã có các tính năng sau:
- xem file JSON 1–50 GB qua mmap, chỉ mục cấu trúc (khoảng 600 MiB/s) và cây lười;
- tìm thường, tìm chính xác (`"…"`) và tìm không phân biệt hoa thường;
- Tìm tất cả;
- sửa, lưu, hoàn tác;
- kiểm tra cấu trúc, thu gọn, định dạng đẹp, nén zip;
- CLI dùng chung một file chạy.

Việc thường làm với file JSON lớn là **tìm một bản ghi**, **kiểm tra chất lượng dữ liệu** và **trích
dữ liệu sang bảng tính**.

Danh sách "Phase 2" ban đầu còn các mục chưa làm: quét SIMD, lập chỉ mục song song, cache chỉ mục ra
đĩa, NDJSON, regex, lọc theo JSONPath, giải phóng nút theo LRU. Ngoài ra có thêm các ứng viên: tìm
không dấu, xem dạng bảng, xuất CSV, thống kê trường, so sánh hai file và che trường nhạy cảm.

Các ràng buộc khi chọn:
- Giữ các nguyên tắc DRY, KISS, YAGNI và Fail Fast.
- Mỗi tính năng phải chạy được trên file 1 GiB trở lên mà không treo giao diện.
- Không thêm phụ thuộc nặng.
- Ưu tiên việc có giá trị cao mà rủi ro thấp.

## Quyết định

Làm theo **ba đợt**; đợt sau chỉ bắt đầu khi đợt trước đã phát hành.

| Đợt | Tính năng |
|---|---|
| **v0.4** | 1. Tìm không dấu · 2. Xem dạng bảng + xuất CSV |
| **v0.5** | 3. Lọc theo điều kiện · 4. Thống kê trường |
| **v0.6** | 5. So sánh hai file theo khoá |
| **Khi có nhu cầu đo được** | Cache chỉ mục, lập chỉ mục song song/SIMD, regex, LRU |
| **Không làm** | NDJSON, che trường nhạy cảm (không có nhu cầu) |

## Các phương án đã xem xét

Giá trị (GT) và độ phức tạp (PT) chấm theo thang 1–5.

### 1. Tìm không dấu ("nguyen van a" khớp "Nguyễn Văn A")

| GT | PT | Rủi ro |
|---|---|---|
| 5 | 2–3 | Trung bình: chỗ khớp không còn dài bằng câu tìm |

- **Cách làm**:
  - Thêm chế độ bỏ dấu cho `matcher` (theo bảng tiếng Việt, gồm cả dạng NFD có dấu rời), rồi chuyển
    về chữ thường.
  - Sửa `Matcher::find` để trả về `(vị trí, độ dài)`.
  - Phần gối nhau giữa các khối tăng lên bằng độ dài khớp tối đa.
  - Thêm nút **"Bỏ dấu"** cạnh nút **Aa**.
- **Ưu điểm**: tìm được tên gõ không dấu hoặc sai dấu, và xử lý luôn giới hạn hiển thị dữ liệu NFD.
- **Nhược điểm**:
  - Phải sửa chỗ khớp chính xác (span) và `resume_after` để dùng độ dài thực của chỗ khớp.
  - Tìm chậm hơn khoảng 1,5–2 lần, vì byte neo chỉ còn là chữ ASCII.

### 2. Xem dạng bảng + xuất CSV cho mảng object

| GT | PT | Rủi ro |
|---|---|---|
| 5 | 3 | Thấp: chỉ đọc, dùng `Navigator`/checkpoint sẵn có |

- **Cách làm**:
  - Cột là hợp các khoá của 1.000 phần tử đầu; cột lồng hiển thị dạng `addr.city`.
  - Dòng ảo hoá lấy bằng `nth_child`.
  - **Xuất CSV** ghi dạng luồng ở luồng nền: UTF-8 có BOM để Excel đọc đúng tiếng Việt, ghi file tạm
    rồi đổi tên.
  - CLI: `csv FILE '$.items' -o out.csv`.
- **Nhược điểm**:
  - Lược đồ cột chỉ là suy đoán từ mẫu: khoá xuất hiện muộn sẽ bị thiếu cột, nên phải ghi rõ cột lấy
    từ bao nhiêu bản ghi.
  - Excel chỉ nhận tối đa 1.048.576 dòng.

### 3. Lọc theo điều kiện (tập con JSONPath filter)

| GT | PT | Rủi ro |
|---|---|---|
| 4 | 3–4 | Trung bình: phạm vi cú pháp dễ phình |

- **Cách làm**:
  - Chỉ hỗ trợ `$.mảng[?(@.trường OP giá_trị)]`, nối nhiều điều kiện bằng `&&` / `||`.
  - OP là `== != < <= > >=` hoặc `contains`.
  - Kết quả hiện trong bảng "Tìm tất cả" có sẵn.
- **Không làm JSONPath đầy đủ** (đệ quy `..`, hàm): theo YAGNI.

### 4. Thống kê trường

| GT | PT |
|---|---|
| 4 | 2–3 |

Với một mảng object, tính theo từng trường:
- số lần có mặt, số lần thiếu, số lần `null`;
- các kiểu giá trị xuất hiện;
- min/max;
- các giá trị phổ biến nhất.

Dùng chung lớp duyệt mảng với tính năng 2 và 3.

### 5. So sánh hai file theo khoá

| Tiêu chí | Đánh giá |
|---|---|
| Giá trị | **4**: so dữ liệu giữa hai kỳ |
| Phức tạp | **4** |
| Công sức | 6–9 ngày |
| Rủi ro | Trung bình: RAM khi số bản ghi rất lớn |

- **Cách làm**:
  - Người dùng chọn đường dẫn mảng và (các) trường khoá ở hai file.
  - Lượt 1 quét file A, lưu bảng băm `khoá → (offset, độ dài, hash nội dung)`. Hash tính trên nội dung
    đã chuẩn hoá: bỏ khoảng trắng; tuỳ chọn không phụ thuộc thứ tự khoá trong object (mặc định bật).
  - Lượt 2 quét file B và phân loại từng bản ghi: **Thêm**, **Xoá**, **Thay đổi**, **Trùng khoá**.
  - Bản ghi "Thay đổi" được so từng trường khi người dùng mở ra xem.
  - Kết quả dùng lại bảng kết quả và xuất CSV (dựng trên lớp duyệt mảng của tính năng 2–4).
  - CLI: `diff A B '$.items' --key id -o ket_qua.csv`.
- **Ưu điểm**: so được file mà công cụ so dòng không xử lý nổi (cùng nội dung nhưng khác thứ tự,
  khác khoảng trắng).
- **Nhược điểm / giới hạn**:
  - RAM khoảng 40 byte mỗi bản ghi của file A: 50 triệu bản ghi cần khoảng 2 GB. Nếu vượt ngưỡng thì
    chia ngăn theo hash ra đĩa (làm sau, khi đo thấy cần).
  - Hai file 20 GB cần khoảng 35 s lập chỉ mục mỗi file, cộng thời gian quét.

### Các phương án hoãn lại

| Tính năng | GT | PT | Điều kiện kích hoạt |
|---|---|---|---|
| Cache chỉ mục ra đĩa | 2 | 2 | File thường dưới 5 GB (mở dưới 9 s); file lớn nhất khoảng 20 GB (mở khoảng 35 s). Kích hoạt khi phải mở lại file 10–20 GB nhiều lần mỗi ngày |
| Lập chỉ mục song song / SIMD | 2 | 5 | Kích hoạt nếu 35 s khi mở file 20 GB bị coi là điểm nghẽn, hoặc RAM chỉ mục của file 20 GB vượt RAM máy (cần đo trên file thật) |
| Regex | 2 | 3 | Có yêu cầu tìm theo mẫu cụ thể |
| LRU giải phóng nút | 1 | 2 | RAM của cây vượt 1 GB trong thực tế |

## Phân tích đánh đổi

- **Giá trị so với rủi ro**:
  - Tính năng 1 và 2 có giá trị cao nhất và dựa trên phần lõi đã kiểm chứng.
  - Song song/SIMD là thay đổi rủi ro nhất nhưng chỉ đem lại vài giây khi mở file.
- **Bảng trước, lọc sau**: lọc và thống kê dùng lại được lớp hiển thị dạng bảng và lớp duyệt mảng.
- **Tìm không dấu**: bỏ dấu phá quy tắc "chỗ khớp dài bằng câu tìm" mà tìm không phân biệt hoa thường
  đang dựa vào. Vì vậy `Matcher` được tổng quát hoá một lần, còn chế độ phân biệt dấu giữ đường nhanh
  `memmem` như cũ.

## Hệ quả

- **Dễ hơn**: tìm tên gõ không dấu, trích dữ liệu sang bảng tính, kiểm tra chất lượng file.
- **Khó hơn**:
  - `matcher` phức tạp hơn.
  - Có thêm chế độ xem bảng, nên phải đồng bộ lựa chọn giữa cây và bảng.
- **Cần xem lại**: số bản ghi mẫu khi suy cột; hiệu năng tìm không dấu trên file 1 GiB; RAM của so sánh
  hai file khi số bản ghi trên 50 triệu.

## Việc cần làm

1. [x] Chốt phạm vi: không làm NDJSON và che trường nhạy cảm; thêm so sánh hai file (v0.6). File
   thường dưới 5 GB, lớn nhất khoảng 20 GB, nên cache chỉ mục và song song tiếp tục hoãn.
2. [x] v0.4: tìm không dấu.
3. [x] v0.4: xem dạng bảng + xuất CSV (GUI và CLI).
4. [ ] v0.5: lớp duyệt mảng dùng chung, rồi lọc theo điều kiện và thống kê trường (thống kê: xong).
5. [ ] v0.6: so sánh hai file theo khoá (GUI + CLI `diff`).
6. [ ] Đo trên file khoảng 20 GB: thời gian mở, RAM chỉ mục.
