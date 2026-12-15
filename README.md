# LB-M5PRO Max Driver cho Linux

Ứng dụng cấu hình chuột Lingbao M5PRO MAX trên Linux, gồm giao diện Electron và backend Rust để giao tiếp USB HID. Dự án hiện có script cài đặt dành cho Fedora; thiết bị hỗ trợ gồm đầu thu 2.4 GHz (`3151:4026`) và kết nối dây (`3151:402d`).

## Cài đặt từ mã nguồn trên Fedora

Máy cần Fedora Desktop x86_64, kết nối Internet trong lần cài đầu tiên và có Git. Mở Terminal rồi chạy:

```bash
sudo dnf install -y git nodejs npm
git clone https://github.com/Th-Luan05/lb-m5pro-max-linux.git
cd lb-m5pro-max-linux
./setup-fedora.sh
```

Script sẽ cài Rust/Cargo và các thư viện phát triển cần thiết, thiết lập udev rule cho chuột, biên dịch backend, cài Electron vào thư mục dự án và tạo launcher trong menu ứng dụng. Script sẽ yêu cầu mật khẩu `sudo` khi cần cài gói hệ thống hoặc cập nhật udev.

Sau khi cài đặt, rút rồi cắm lại chuột hoặc đầu thu để áp dụng quyền truy cập USB. Khởi chạy bằng:

```bash
./run.sh
```

Cũng có thể mở **LB-M5PRO Max Driver** từ menu ứng dụng. Không chạy ứng dụng bằng `sudo`. Backend lắng nghe trên `127.0.0.1:3814`; nếu cổng này đang được chương trình khác sử dụng, hãy dừng chương trình đó rồi chạy lại.

## Build và cài RPM

Trên máy Fedora dùng để build, cài thêm `rpm-build`, sau đó chạy cài đặt phía trên để có backend và Electron:

```bash
sudo dnf install -y rpm-build
./build-rpm.sh
```

RPM được tạo trong `dist-rpm/`. Cài RPM trên Fedora bằng:

```bash
sudo dnf install ./dist-rpm/lb-m5pro-max-driver-*.rpm
```

Gói RPM cài ứng dụng, launcher, desktop entry và udev rule. File spec hiện tắt tự động khai báo các phụ thuộc runtime; trên bản Fedora tối giản có thể cần cài thêm thư viện desktop hoặc HID còn thiếu.

## Gỡ cài đặt RPM

```bash
sudo dnf remove lb-m5pro-max-driver
```

## Xử lý sự cố

- Nếu ứng dụng không nhận chuột, kiểm tra thiết bị đã được cắm lại sau khi cài udev rule; nếu vẫn chưa có quyền truy cập, đăng xuất/đăng nhập lại hoặc khởi động lại máy.
- Nếu `run.sh` báo thiếu backend hoặc Electron, chạy lại `./setup-fedora.sh` và kiểm tra máy có Internet.
- Nếu backend không khởi động, kiểm tra cổng `3814` có đang được sử dụng hay không.