# Goat

Ứng dụng desktop cho Windows 11. Một tệp goat.exe chạy thanh tác vụ Smooth và cửa sổ Dynamic Island của PixelPerch trên cùng một luồng giao diện, dùng chung vòng lặp Windows và thiết bị Direct3D 11. Khi thay thanh tác vụ Windows, Goat vẫn chạy một tiến trình bảo vệ riêng để khôi phục thanh tác vụ nếu ứng dụng gặp sự cố.

## Chạy trong PowerShell

Từ H:\HUONG\goat chạy một trong các lệnh sau.

```powershell
.\out\goat.exe --try
.\out\goat.exe --quit
.\out\goat.exe
.\out\goat.exe --restore
```

Dùng --try để giữ thanh tác vụ Windows. Thoát bằng --quit trước khi chuyển chế độ. Chạy không tham số để thay thanh tác vụ. Nếu cần khôi phục thanh tác vụ Windows sau sự cố, dùng --restore.

Cấu hình chính nằm ở %LOCALAPPDATA%\Goat, cấu hình Island ở thư mục con Island. Dùng cài đặt của thanh chính để quản lý khởi động cùng Windows. Mở Settings → General → Dynamic Island để chỉnh Island. Mục Quit Goat ở Island đóng cả hai phần. Goat ẩn dock thứ hai và các tùy chọn khởi động, cập nhật riêng của Island. Hai phần vẫn lưu cài đặt riêng. Nếu mất thiết bị đồ họa, Goat có thể đóng và cần được mở lại.

## Quyền riêng tư và kiểm tra bản chạy

Chạy bằng tài khoản thông thường. Chế độ --try vẫn dùng cấu hình thật và có thể ghi dữ liệu cục bộ. Kiểm tra Settings → Privacy, các cài đặt thông báo của thanh chính, cùng mục Tabs và Popups của Island trước khi dùng với nội dung nhạy cảm. Hai phần có cài đặt riêng về clipboard. Tắt ở một phần không tắt phần còn lại.

Bản MSVC giới hạn các DLL nhập tĩnh ở System32 và đặt System32 làm thư mục tìm DLL mặc định. Chỉ tải mã từ nguồn tin cậy. So sánh tệp sau khi sao chép bằng Get-FileHash .\out\goat.exe -Algorithm SHA256. Việc so sánh chỉ xác nhận hai bản trùng nhau.

Bản đã thử có SHA-256 BA5237110C99150AE126BE3D406B6F651941DBC4E4E4774C97268D4D75D3F407. Sau khi biên dịch lại, mã băm có thể thay đổi. Hai thư viện được RustSec đánh dấu ngừng bảo trì là chrono 0.4.46 (lịch) và chrono-tz 0.10.4 (kiểm thử). Cần kiểm tra lại Cargo.lock khi cập nhật.

## Biên dịch

Dùng Rust stable MSVC, Visual Studio C++ Build Tools và Windows SDK. Chạy từ thư mục gốc.

```powershell
cargo build --locked --profile fast --bin goat
cargo test --locked --workspace --profile fast
```

Bản vừa build nằm ở target\fast\goat.exe. Đóng Goat trước khi sao chép bản mới vào out. Các script cài đặt và phát hành trong pixelperch dành cho dự án gốc.

## Nguồn và giấy phép

- [Smooth](https://github.com/fursonek/smooth/tree/f8599a83c7216d11eca02cb884f4af203839281f) 0.6.0, GPL-3.0-only. Xem [LICENSE](LICENSE) và [GOAT.md](GOAT.md).
- [PixelPerch](https://github.com/Rover1218/PixelPerch/tree/d593700863bc7b14939ebeab5210da4be3ade865) 1.4.1, MIT, © 2026 Rover1218. Xem [giấy phép](island/LICENSE) và [tài liệu gốc](island/README.md).

Bản tích hợp Goat dùng GPL-3.0-only. Giữ thông báo bản quyền và giấy phép của các thành phần khi phân phối. Goat dùng chung Cargo.lock, giữ hai phiên bản windows crate tương ứng và tắt tự cập nhật từ hai dự án gốc.
