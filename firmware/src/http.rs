//! Pembuat permintaan **HTTP/1.1 POST** dan parser status respons secara murni (*Functional Core*).
//!
//! Seluruh fungsi pada modul ini bersifat *pure*, imutabel (tanpa variabel `mut` pada logika
//! domain), bebas I/O, dan memformat payload `Snapshot` melalui `core::fmt::Display`.
//!
//! Referensi protokol:
//! - **RFC 9110** (*HTTP Semantics*) & **RFC 9112** (*HTTP/1.1 Messaging*).
//! - **RFC 8259** (*The JavaScript Object Notation (JSON) Data Interchange Format*).
//! - **RFC 791** (*Internet Protocol — IPv4 Dotted-Decimal Notation*).

use core::fmt::{self, Display, Formatter, Write};

use crate::protocol::Snapshot;

/// Target tujuan pengiriman HTTP POST ke Gateway Modul 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpTarget<'a> {
    /// Alamat IPv4 server Gateway Modul 2 (misalnya `"192.168.1.100"`).
    pub host: &'a str,
    /// Port TCP server HTTP tujuan (misalnya `8080`).
    pub port: u16,
    /// Path endpoint HTTP POST (misalnya `"/api/v1/m2/snapshot"`).
    pub path: &'a str,
    /// Identitas unik node ESP32 yang dikirim pada header `X-Device-Id`.
    pub device_id: &'a str,
}

/// Penghitung panjang byte tanpa alokasi buffer untuk menentukan header `Content-Length`
/// sesuai syarat panjang pesan tetap **RFC 9112 Section 6.2**.
struct ByteCounter(usize);

impl Write for ByteCounter {
    /// Mengakumulasi panjang string UTF-8 yang diformat ke dalam penghitung byte.
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 += s.len();
        Ok(())
    }
}

/// Menghitung jumlah byte hasil serialisasi objek `Display` secara murni tanpa alokasi *heap*.
///
/// Digunakan oleh `HttpPostRequest::fmt` untuk menentukan nilai header `Content-Length`
/// secara eksak sebelum menulis header dan body JSON (RFC 9110 Section 8.6).
pub fn encoded_len<T: Display>(value: &T) -> usize {
    let mut counter = ByteCounter(0);
    let _ = write!(counter, "{value}");
    counter.0
}

/// Mem-parsing string alamat IPv4 desimal bertitik (`"a.b.c.d"`) menjadi `[u8; 4]` secara
/// murni tanpa `mut` menggunakan dekonstruksi `split_once('.')`.
///
/// Mengembalikan `None` apabila jumlah oktet bukan 4 (kurang dari 3 titik atau ada titik
/// tambahan pada oktet keempat) atau ada oktet di luar rentang `0..=255` (Referensi: **RFC 791**).
pub fn parse_ipv4(text: &str) -> Option<[u8; 4]> {
    let (a, rest) = text.trim().split_once('.')?;
    let (b, rest) = rest.split_once('.')?;
    let (c, d) = rest.split_once('.')?;
    Some([
        a.parse::<u8>().ok()?,
        b.parse::<u8>().ok()?,
        c.parse::<u8>().ok()?,
        d.parse::<u8>().ok()?,
    ])
}

/// Mem-parsing string nomor port TCP (`"1".."65535"`) menjadi `u16` non-nol secara murni
/// (Referensi: **RFC 9293** Transmission Control Protocol).
pub fn parse_port(text: &str) -> Option<u16> {
    text.trim().parse::<u16>().ok().filter(|&p| p > 0)
}

/// Mem-parsing baris status awal respons HTTP (`"HTTP/1.1 200 OK\r\n..."`) menjadi kode
/// status numerik `u16` secara murni (Referensi: **RFC 9112 Section 4**, *Status Line*).
pub fn parse_http_status(response: &[u8]) -> Option<u16> {
    let text = core::str::from_utf8(response).ok()?;
    let first_line = text.lines().next()?;
    let status_token = first_line.split_whitespace().nth(1)?;
    status_token.parse::<u16>().ok()
}

/// Mengembalikan `true` apabila kode status HTTP menandakan keberhasilan kelas `2xx`
/// (`200..=299`, Referensi: **RFC 9110 Section 15.3**, *Successful 2xx*).
pub fn is_http_success(status_code: u16) -> bool {
    (200..300).contains(&status_code)
}

/// Representasi permintaan **HTTP/1.1 POST** lengkap dengan header dan body JSON `Snapshot`.
pub struct HttpPostRequest<'a> {
    /// Alamat tujuan dan identitas perangkat.
    pub target: HttpTarget<'a>,
    /// Payload sensor yang diserialisasi oleh `Snapshot::fmt`.
    pub snapshot: &'a Snapshot,
}

impl Display for HttpPostRequest<'_> {
    /// Memformat permintaan HTTP/1.1 POST lengkap beserta `Content-Length` akurat tanpa I/O
    /// sesuai struktur pesan **RFC 9112**.
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let content_length = encoded_len(self.snapshot);
        write!(
            f,
            "POST {path} HTTP/1.1\r\n\
             Host: {host}:{port}\r\n\
             Content-Type: application/json\r\n\
             X-Device-Id: {device_id}\r\n\
             Connection: close\r\n\
             Content-Length: {content_length}\r\n\
             \r\n\
             {snapshot}",
            path = self.target.path,
            host = self.target.host,
            port = self.target.port,
            device_id = self.target.device_id,
            snapshot = self.snapshot,
        )
    }
}
