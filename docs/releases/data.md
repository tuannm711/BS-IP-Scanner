Dữ liệu lỗ hổng cho BS IP Scanner. Đây không phải một phiên bản của phần mềm.

Trong phần mềm, mở Bảo mật và bấm **Cập nhật dữ liệu**; phần mềm tự tải, kiểm tra chữ ký rồi dùng. Máy không có internet: chép `BSIPFlaws.dat` sang và chọn **Lấy từ tệp**.

Ngày của dữ liệu là dòng thứ hai của `BSIPFlaws.txt`. File được làm lại khoảng mỗi tháng một lần.

---

Known weaknesses for BS IP Scanner, not a version of the app. The app fetches it itself and checks its signature. Made with `scripts/make-flaws.ps1` from the National Vulnerability Database and the list of known exploited vulnerabilities of CISA. This product uses data from the NVD API but is not endorsed or certified by the NVD.
