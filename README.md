![goat — dê trắng trên đỉnh núi dưới vầng trăng vàng](docs/images/cover.png)

<h1 align="center">goat · Thanh tác vụ nổi và Dynamic Island cho Windows 11</h1>

<p align="center">
  <strong><a href="https://github.com/hl2802/goat/raw/refs/heads/main/out/goat.exe">Tải goat.exe cho Windows x64</a></strong>
  &nbsp; · &nbsp; <a href="#chay">Chạy lần đầu</a>
  &nbsp; · &nbsp; <a href="#thoat">Thoát và khôi phục</a>
  &nbsp; · &nbsp; <a href="#build">Tự biên dịch</a>
</p>

Đang viết dở một tài liệu, bạn muốn đổi bài nhạc, xem cuộc hẹn tiếp theo rồi đặt 25 phút tập trung. Với **goat**, bạn làm cả ba việc ngay từ thanh tác vụ và quay lại dòng đang viết.

![Thanh tác vụ nổi với mức sử dụng CPU, RAM, thời tiết, đồng hồ và các ứng dụng](docs/images/bar.png)

**Thanh tác vụ nổi** đặt ứng dụng, đồng hồ và thông tin hệ thống trong tầm mắt. **Dynamic Island** cho bạn chọn những thẻ và cửa sổ bật lên cần xem. Cả hai chạy từ một tệp `goat.exe`.

> [!IMPORTANT]
> Tệp EXE hiện chưa có chữ ký Authenticode được xác minh. GOAT chưa được SignPath Foundation chấp thuận. Xem [đánh giá điều kiện ký số](docs/audit/SIGNPATH_READINESS.md), [Code signing policy (dự kiến)](CODE_SIGNING.md) và [bản dự thảo quyền riêng tư](PRIVACY.md). Chữ ký số không thay thế kiểm tra bảo mật.

<a id="chay"></a>
## Chạy lần đầu

> [!TIP]
> Dùng **`--try`** lần đầu để giữ thanh tác vụ và phím tắt của Windows. Bản mới giữ thanh tác vụ Windows theo mặc định trên máy chưa có cấu hình. Để thay thế, mở **Cài đặt → Chung → Thay thế thanh tác vụ** trong chế độ thông thường.

### Đã tải tệp EXE

Lưu [goat.exe](https://github.com/hl2802/goat/raw/refs/heads/main/out/goat.exe) vào một thư mục riêng. Mở thư mục đó trong File Explorer, gõ `powershell` vào thanh địa chỉ rồi nhấn **Enter**. Chạy lệnh sau bằng tài khoản thông thường.

```powershell
.\goat.exe --try
```

### Muốn clone từ GitHub

Bản trên nhánh `main` đã có sẵn [out/goat.exe](out/goat.exe). Nếu đã cài Git, bạn chỉ cần chạy các lệnh sau trong PowerShell. Rust chỉ cần thiết khi tự biên dịch.

```powershell
git clone https://github.com/hl2802/goat.git
cd goat\out
.\goat.exe --try
```

Sau khi thử, chạy `.\goat.exe --quit`, rồi mở `.\goat.exe` để dùng cấu hình cá nhân. Muốn tìm goat trong menu Start, chạy `.\goat.exe --install` để cài cho tài khoản Windows hiện tại. Bạn cũng có thể tiếp tục dùng bản portable.

Tệp EXE đi kèm là bản dựng chưa ký. Xem [quy trình biên dịch và kiểm tra](docs/engineering/BUILD_PIPELINE.md) nếu muốn tự tạo bản chạy.

## Ba việc nên thử

1. **Bắt đầu một phiên tập trung.** Mở bảng chính và chọn **Tập trung 25**. Bạn vẫn có thể tạm dừng nhạc hoặc chuyển bài ngay trên bảng.
2. **Xem lịch trong ngày.** Chọn một ngày trên lịch để xem các cuộc hẹn. Mở **Việc cần làm** để ghi nhanh việc tiếp theo.
3. **Chọn những gì xuất hiện trên màn hình.** Nhấn biểu tượng bánh răng, mở **Chung → Dynamic Island → Cài đặt**, rồi xem các mục **Tabs** và **Popups**.

<p align="center">
  <img src="docs/images/home.png" width="42%" alt="Giao diện tối với bảng điều khiển nhạc, mục đã lưu và lịch trong ngày">
  &nbsp;
  <img src="docs/images/notes.png" width="42%" alt="Giao diện sáng với hẹn giờ tập trung và thẻ thông báo">
</p>
<p align="center"><em>Cùng một bảng chính ở chế độ tối và sáng. Các ảnh giao diện dùng dữ liệu minh họa.</em></p>

## Dynamic Island ở cạnh trên màn hình

Khi thu gọn, Island chỉ chiếm một khoảng nhỏ ở giữa mép trên màn hình. Mở Island và chọn một biểu tượng trên hàng thẻ để chuyển giữa các công cụ.

![Dynamic Island thu gọn với đồng hồ và ngày tháng](island/docs/pictures/closed.png)

| Nghe nhạc lúc làm việc | Điều khiển nhanh |
| :--- | :--- |
| [![Thẻ nhạc trên nền hồ lúc hoàng hôn](docs/images/island-music.png)](docs/images/island-music.png) | [![Thẻ điều khiển trên nền núi lúc bình minh](docs/images/island-controls.png)](docs/images/island-controls.png) |
| Chọn **nốt nhạc** để chuyển bài, tạm dừng hoặc kéo thanh tiến độ đến đoạn muốn nghe. | Chọn **bánh răng** để chỉnh âm lượng, độ sáng hoặc truy cập Wi-Fi và Bluetooth. |

*Hai ảnh minh họa dựa trên giao diện của goat. Nhấn vào ảnh để xem kích thước đầy đủ.*

![Trang Chung với nút mở cài đặt Dynamic Island, tùy chọn ngôn ngữ và khởi động cùng Windows](docs/images/settings-general.png)

Trong **Chung**, bạn cũng có thể chọn kích thước, đổi ngôn ngữ và bật **Khởi động cùng Windows**. Nếu muốn dùng hằng ngày, hãy lưu tệp ở vị trí cố định trước khi bật tùy chọn này.

<a id="thoat"></a>
## Thoát, đổi chế độ và khôi phục

Để đóng cả hai phần, nhấn chuột phải vào Dynamic Island và chọn **Quit goat**, hoặc mở **Cài đặt → Giới thiệu → Thoát**. Bạn cũng có thể dùng PowerShell trong thư mục chứa tệp EXE.

| Bạn muốn làm gì? | Lệnh |
| --- | --- |
| Xem thông tin chẩn đoán | `.\goat.exe --diagnostics` |
| Khởi động lại | `.\goat.exe --restart` |
| Mở cấu hình thật để xử lý sự cố, giữ thanh tác vụ Windows | `.\goat.exe --safe-mode` |
| Thoát hoàn toàn | `.\goat.exe --quit` |
| Mở lại ở chế độ thông thường | `.\goat.exe` |
| Mở cạnh thanh tác vụ Windows | `.\goat.exe --try` |
| Hiện lại thanh tác vụ Windows nếu vẫn bị ẩn sau khi thoát | `.\goat.exe --restore` |

**Hãy thoát trước khi đổi chế độ.** Khi goat thay thanh tác vụ, Task Manager có thể hiển thị hai tiến trình cùng tên. Tiến trình thứ hai giúp khôi phục thanh tác vụ nếu ứng dụng gặp sự cố.

## Câu hỏi thường gặp

<details>
<summary><strong>Windows báo thiếu VCRUNTIME140.dll?</strong></summary>

Cài [Microsoft Visual C++ Redistributable x64](https://aka.ms/vc14/vc_redist.x64.exe) rồi mở lại goat.

</details>

<details>
<summary><strong>Vì sao Dynamic Island không đọc được thông báo?</strong></summary>

Bản portable không cài chứng chỉ hay đăng ký gói MSIX. Nếu Windows yêu cầu danh tính gói, thẻ thông báo của Island sẽ báo giới hạn này. Nhấn **Win + N** để xem lịch sử thông báo Windows.

</details>

<details>
<summary><strong>goat lưu gì trên máy và có thể tắt lịch sử sao chép không?</strong></summary>

Cấu hình chính nằm trong `%LOCALAPPDATA%\goat`. Dynamic Island dùng thư mục con `Island`. Chế độ `--try` dùng thư mục tạm riêng. Hãy sao lưu và khôi phục trong chế độ thông thường. Tệp `.goat` có thể chứa cấu hình, nội dung ghi chú, lịch và công việc cá nhân. Hãy giữ riêng tệp này. Nếu goat đóng sau khi khôi phục, mở lại để áp dụng dữ liệu.

Hai phần có cài đặt clipboard riêng. Nếu xử lý nội dung nhạy cảm, hãy kiểm tra **Quyền riêng tư** và **Thông báo** của thanh chính, cùng các mục **Tabs** và **Popups** của Island. Để tắt lịch sử sao chép ở cả hai nơi, hãy kiểm tra từng phần.

</details>

<a id="build"></a>
## Tự biên dịch

Trên Windows 11 x64, cài **Rust stable MSVC**, **Visual Studio Build Tools** với gói **Desktop development with C++** và **Windows SDK**. Mở PowerShell tại thư mục gốc của repo, nơi có `Cargo.toml`. Nếu đang ở `goat\out`, chạy `cd ..` trước.

```powershell
cargo build --locked --profile fast --bin goat
cargo test --locked --workspace --profile fast
```

Thoát phiên goat đang chạy rồi thử bản vừa biên dịch.

```powershell
.\target\fast\goat.exe --try
```

Bản mới nằm trong `target\fast`. Lệnh build giữ nguyên bản có sẵn trong `out`.

<details>
<summary><strong>Kiến trúc, kiểm tra tệp và giới hạn kỹ thuật</strong></summary>

- Thanh tác vụ và Dynamic Island dùng chung luồng giao diện, vòng lặp Windows và thiết bị Direct3D 11. Nếu mất thiết bị đồ họa, bạn có thể cần mở lại goat.
- Bản MSVC dùng System32 làm thư mục tìm DLL mặc định. Chỉ chạy tệp từ nguồn bạn tin cậy. Dùng `Get-FileHash .\out\goat.exe -Algorithm SHA256` tại thư mục gốc để đối chiếu với bản đã sao chép. Mã băm trùng nhau chỉ xác nhận hai bản giống nhau.
- Trong **Giới thiệu**, goat có thể kiểm tra phiên bản từ [GitHub Releases](https://github.com/hl2802/goat/releases). Tính năng tự cài bản cập nhật đang tắt. Khi cập nhật `Cargo.lock`, kiểm tra lại cảnh báo RustSec về `chrono` 0.4.46 và `chrono-tz` 0.10.4.
- Các biến môi trường tùy chọn của thanh chính gồm `GOAT_HOME`, `GOAT_SCREEN` và `GOAT_TEST`.

</details>

## Chữ ký số & Bảo mật

Dịch vụ ký số miễn phí được cung cấp bởi [SignPath.io](https://signpath.io/), chứng chỉ từ [SignPath Foundation](https://signpath.org/) (đang trong quy trình đăng ký/cấu hình cho các bản phát hành chính thức trên [GitHub Releases](https://github.com/hl2802/goat/releases)).

- Chính sách ký số: [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md)
- Chính sách quyền riêng tư: [PRIVACY.md](PRIVACY.md)
- Chính sách bảo mật: [SECURITY.md](SECURITY.md)

Để xác minh tệp `goat.exe` tải từ GitHub Releases:

```powershell
Get-AuthenticodeSignature .\goat.exe | Format-List Status, SignerCertificate, TimeStamperCertificate
Get-FileHash .\goat.exe -Algorithm SHA256
```

## Giấy phép

goat dùng [GPL-3.0-only](LICENSE). Giữ các thông báo bản quyền MIT trong [Island](island/LICENSE), [compose](crates/compose/LICENSE-MIT), [motion](crates/motion/LICENSE-MIT) và [shapes](crates/shapes/LICENSE-MIT).

Mã nền thanh tác vụ 0.6.0 có mã phiên bản f8599a83c7216d11eca02cb884f4af203839281f. Mã nền Island 1.4.1 của Rover1218 có mã phiên bản d593700863bc7b14939ebeab5210da4be3ade865.
