# goat

Ứng dụng desktop cho Windows 11. Một tệp goat.exe chạy thanh tác vụ và cửa sổ Dynamic Island trên cùng một luồng giao diện, dùng chung vòng lặp Windows và thiết bị Direct3D 11. Khi thay thanh tác vụ Windows, goat vẫn chạy một tiến trình bảo vệ riêng để khôi phục thanh tác vụ nếu ứng dụng gặp sự cố.

## Chạy trong PowerShell

Từ H:\HUONG\goat chạy một trong các lệnh sau.

```powershell
.\out\goat.exe --try
.\out\goat.exe --quit
.\out\goat.exe
.\out\goat.exe --restore
```

Dùng --try để giữ thanh tác vụ Windows. Thoát bằng --quit trước khi chuyển chế độ. Chạy không tham số để thay thanh tác vụ. Nếu cần khôi phục thanh tác vụ Windows sau sự cố, dùng --restore.

Cấu hình chính nằm ở %LOCALAPPDATA%\goat, cấu hình Island ở thư mục con Island. Dùng cài đặt của thanh chính để quản lý khởi động cùng Windows. Mở Settings → General → Dynamic Island để chỉnh Island. Mục Quit goat ở Island đóng cả hai phần. goat ẩn dock thứ hai và các tùy chọn khởi động, cập nhật riêng của Island. Hai phần vẫn lưu cài đặt riêng. Nếu mất thiết bị đồ họa, goat có thể đóng và cần được mở lại.

## Quyền riêng tư và kiểm tra bản chạy

Chạy bằng tài khoản thông thường. Chế độ --try vẫn dùng cấu hình thật và có thể ghi dữ liệu cục bộ. Kiểm tra Settings → Privacy, các cài đặt thông báo của thanh chính, cùng mục Tabs và Popups của Island trước khi dùng với nội dung nhạy cảm. Hai phần có cài đặt riêng về clipboard. Tắt ở một phần không tắt phần còn lại.

Bản MSVC giới hạn các DLL nhập tĩnh ở System32 và đặt System32 làm thư mục tìm DLL mặc định. Chỉ tải mã từ nguồn tin cậy. So sánh tệp sau khi sao chép bằng Get-FileHash .\out\goat.exe -Algorithm SHA256. Việc so sánh chỉ xác nhận hai bản trùng nhau.

Hai thư viện được RustSec đánh dấu ngừng bảo trì là chrono 0.4.46 (lịch) và chrono-tz 0.10.4 (kiểm thử). Cần kiểm tra lại Cargo.lock khi cập nhật.

## Biên dịch

Dùng Rust stable MSVC, Visual Studio C++ Build Tools và Windows SDK. Chạy từ thư mục gốc.

```powershell
cargo build --locked --profile fast --bin goat
cargo test --locked --workspace --profile fast
```

Bản vừa build nằm ở target\fast\goat.exe. Đóng goat trước khi sao chép bản mới vào out.

## Thông báo và cập nhật

Bản portable không cài chứng chỉ, không đăng ký gói MSIX và không tải cập nhật từ dự án gốc. Nếu Windows yêu cầu danh tính gói, thẻ thông báo của Island sẽ báo giới hạn này. Dùng lịch sử thông báo Windows bằng Win + N.

Tệp sao lưu mới có đuôi \`.goat\`. Khi khôi phục, có thể chọn bản sao lưu cũ. Các biến môi trường tùy chọn của thanh chính là GOAT_HOME, GOAT_SCREEN và GOAT_TEST.

## Giấy phép

goat dùng [GPL-3.0-only](LICENSE). Giữ các thông báo bản quyền MIT trong [Island](island/LICENSE), [compose](crates/compose/LICENSE-MIT), [motion](crates/motion/LICENSE-MIT) và [shapes](crates/shapes/LICENSE-MIT).

Mã nền thanh tác vụ 0.6.0 có mã phiên bản f8599a83c7216d11eca02cb884f4af203839281f. Mã nền Island 1.4.1 của Rover1218 có mã phiên bản d593700863bc7b14939ebeab5210da4be3ade865.
