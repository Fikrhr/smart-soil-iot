//! Klien jaringan Wi-Fi Station (STA) + `smoltcp` TCP/DHCP (*Imperative Shell*)
//! untuk mengirimkan JSON `Snapshot` Modul 1 ke Gateway Modul 2 melalui **HTTP POST**.
//!
//! Seluruh pemformatan request HTTP, parsing IPv4/port, dan parsing status HTTP dipisahkan
//! ke modul murni `crate::http`, sehingga modul ini hanya mengurus efek samping I/O jaringan.
//!
//! Referensi:
//! - **Espressif `esp-radio` Documentation** (*Wi-Fi Station Mode*, kebutuhan heap 47–57 KB).
//! - **RFC 2131** (*Dynamic Host Configuration Protocol — DHCPv4*).
//! - **RFC 9293** (*Transmission Control Protocol*) & **RFC 6335** (port dinamis `49152..=65535`).

use alloc::{boxed::Box, format, string::String, vec};
use core::{
    fmt::Write,
    future::Future,
    pin::pin,
    task::{Context, Poll, RawWaker, RawWakerVTable, Waker},
};

use esp_hal::peripherals::WIFI;
use esp_hal::time::{Duration, Instant};
use esp_radio::wifi::{
    AuthenticationMethodConfig, Config as WifiModeConfig, ControllerConfig, Interface,
    WifiController, WifiRxToken, WifiTxToken, sta::StationConfig,
};
use smoltcp::iface::{Config as IfaceConfig, Interface as NetInterface, SocketHandle, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium, RxToken, TxToken};
use smoltcp::socket::{dhcpv4, tcp};
use smoltcp::time::Instant as SmoltcpInstant;
use smoltcp::wire::{EthernetAddress, HardwareAddress, IpAddress, IpCidr, Ipv4Address};

use crate::config::{HTTP_POST_TIMEOUT_MS, WIFI_CONNECT_TIMEOUT_MS};
use crate::http::{
    HttpPostRequest, HttpTarget, is_http_success, parse_http_status, parse_ipv4, parse_port,
};
use crate::protocol::{Snapshot, emit_wifi_status};
use crate::sensors::delay_ms;

/// MTU standar IEEE 802.3 Ethernet (`1500` byte) yang diekspos antarmuka STA ke `smoltcp`.
const WIFI_MTU: usize = 1500;

/// Ukuran buffer RX/TX soket TCP `smoltcp` (`1536` byte, dialokasikan di heap agar ukuran
/// frame stack tetap aman di bawah batas 1024 byte `clippy::large_stack_frames`).
const TCP_BUF_SIZE: usize = 1536;

/// Awal rentang port sumber dinamis/ephemeral IANA (`49152..=65535`, Referensi: **RFC 6335**).
const EPHEMERAL_PORT_BASE: u16 = 49_152;

/// Rentang rotasi port lokal per siklus untuk menghindari tabrakan `TIME_WAIT` antar-request.
const EPHEMERAL_PORT_SPAN: u16 = 10_000;

/// Kesalahan terstruktur pada koneksi Wi-Fi atau transaksi HTTP POST.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpSendError {
    /// Konfigurasi `M2_HOST` atau `M2_PORT` tidak valid.
    InvalidTarget,
    /// Wi-Fi STA belum tersambung ke Access Point.
    WifiDisconnected,
    /// Node belum memperoleh alamat IPv4 dari DHCP.
    NoIpAddress,
    /// Koneksi TCP atau transaksi HTTP melampaui batas waktu (`HTTP_POST_TIMEOUT_MS`).
    Timeout,
    /// Server HTTP Modul 2 menolak payload (status di luar `200..=299`) atau menutup koneksi.
    HttpStatus(Option<u16>),
}

impl HttpSendError {
    /// Mengembalikan kode ringkas statis untuk log serial NDJSON secara murni.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidTarget => "invalid_target",
            Self::WifiDisconnected => "wifi_disconnected",
            Self::NoIpAddress => "no_ip_address",
            Self::Timeout => "timeout",
            Self::HttpStatus(_) => "http_error",
        }
    }
}

/// Pembungkus `esp_radio::wifi::Interface` agar memenuhi trait `smoltcp::phy::Device`.
struct SmoltcpWifiDevice(Interface);

/// Token penerima frame Ethernet dari antrean RX `esp-radio` untuk `smoltcp`.
struct SmoltcpRxToken(WifiRxToken);

/// Token pengirim frame Ethernet menuju antrean TX `esp-radio` untuk `smoltcp`.
struct SmoltcpTxToken(WifiTxToken);

impl RxToken for SmoltcpRxToken {
    /// Mengkonsumsi buffer frame yang diterima driver Wi-Fi dan meneruskannya ke parser `smoltcp`.
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&[u8]) -> R,
    {
        self.0.consume_token(|buf| f(buf))
    }
}

impl TxToken for SmoltcpTxToken {
    /// Mengalokasikan frame TX berukuran `len`, mengisinya melalui closure `f`, lalu mengirimkannya.
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        self.0.consume_token(len, f)
    }
}

impl Device for SmoltcpWifiDevice {
    type RxToken<'a>
        = SmoltcpRxToken
    where
        Self: 'a;
    type TxToken<'a>
        = SmoltcpTxToken
    where
        Self: 'a;

    /// Mengambil pasangan token RX/TX apabila ada paket masuk dari driver `esp-radio`.
    fn receive(
        &mut self,
        _timestamp: SmoltcpInstant,
    ) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        self.0
            .receive()
            .map(|(rx, tx)| (SmoltcpRxToken(rx), SmoltcpTxToken(tx)))
    }

    /// Meminta token TX apabila antrean kirim driver Wi-Fi siap menerima paket baru.
    fn transmit(&mut self, _timestamp: SmoltcpInstant) -> Option<Self::TxToken<'_>> {
        self.0.transmit().map(SmoltcpTxToken)
    }

    /// Mendeklarasikan kapabilitas antarmuka Ethernet dengan MTU `1500` byte ke `smoltcp`.
    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.max_transmission_unit = WIFI_MTU;
        caps.medium = Medium::Ethernet;
        caps
    }
}

/// Membuat `Waker` tanpa-aksi (*noop*) untuk polling *bounded* pada `Future` koneksi Wi-Fi.
fn noop_waker() -> Waker {
    const VTABLE: RawWakerVTable =
        RawWakerVTable::new(|ptr| RawWaker::new(ptr, &VTABLE), |_| {}, |_| {}, |_| {});
    // SAFETY: VTABLE tidak mendereferensi pointer null dan semua callback bebas efek samping.
    unsafe { Waker::from_raw(RawWaker::new(core::ptr::null(), &VTABLE)) }
}

/// Menjalankan satu `Future` hingga selesai atau hingga melampaui batas `timeout_ms` milidetik
/// agar loop sensor utama tidak pernah terblokir permanen.
fn poll_future_with_timeout<F: Future>(future: F, timeout_ms: u64) -> Option<F::Output> {
    let mut fut = pin!(future);
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let started = Instant::now();

    loop {
        if let Poll::Ready(out) = fut.as_mut().poll(&mut cx) {
            return Some(out);
        }
        if started.elapsed() >= Duration::from_millis(timeout_ms) {
            return None;
        }
        delay_ms(10);
    }
}

/// Mengonversi stempel waktu `esp_hal::time::Instant` ke `smoltcp::time::Instant`.
fn smoltcp_now() -> SmoltcpInstant {
    let millis = Instant::now().duration_since_epoch().as_millis() as i64;
    SmoltcpInstant::from_millis(millis)
}

/// Memilih nomor port sumber ephemeral (`49152..=59151`) secara deterministik dari `cycle`
/// agar koneksi TCP baru tidak bertabrakan dengan status `TIME_WAIT` (Referensi: **RFC 6335**).
fn ephemeral_port_for(cycle: u32) -> u16 {
    EPHEMERAL_PORT_BASE + ((cycle as u16) % EPHEMERAL_PORT_SPAN)
}

/// Merender seluruh permintaan HTTP/1.1 POST menjadi `String` secara deterministik menggunakan
/// `HttpPostRequest::fmt`.
fn format_http_payload(target: HttpTarget<'_>, snap: &Snapshot) -> String {
    let mut payload = String::new();
    let _ = write!(
        payload,
        "{}",
        HttpPostRequest {
            target,
            snapshot: snap
        }
    );
    payload
}

/// Membangun konfigurasi Station Wi-Fi (`Open` jika password kosong, `WpaWpa2Personal` jika diisi)
/// secara murni tanpa efek samping perangkat keras.
fn build_station_config(ssid: &str, password: &str) -> Option<WifiModeConfig> {
    let ssid_val = ssid.try_into().ok()?;
    let auth = if password.is_empty() {
        AuthenticationMethodConfig::Open
    } else {
        AuthenticationMethodConfig::WpaWpa2Personal(password.try_into().ok()?)
    };
    Some(WifiModeConfig::Station(
        StationConfig::default()
            .with_ssid(ssid_val)
            .with_authentication(auth),
    ))
}

/// Klien Wi-Fi STA dan HTTP POST (`smoltcp`) yang menjaga loop sensor tetap non-blocking.
pub struct WifiHttpClient<'d> {
    controller: WifiController<'d>,
    device: SmoltcpWifiDevice,
    iface: NetInterface,
    sockets: SocketSet<'static>,
    dhcp_handle: SocketHandle,
    tcp_handle: SocketHandle,
    ssid: &'static str,
    password: &'static str,
    last_ip: Option<Ipv4Address>,
}

impl<'d> WifiHttpClient<'d> {
    /// Menginisialisasi antarmuka Wi-Fi STA, stack `smoltcp`, soket DHCPv4 (**RFC 2131**),
    /// dan soket TCP (**RFC 9293**), lalu menyambung ke AP dengan batas `WIFI_CONNECT_TIMEOUT_MS`.
    pub fn init(
        wifi_peripheral: WIFI<'d>,
        ssid: &'static str,
        password: &'static str,
        seed: u64,
    ) -> Option<Self> {
        let mut controller =
            WifiController::new(wifi_peripheral, ControllerConfig::default()).ok()?;
        let sta_iface = Interface::station();
        let mac = sta_iface.mac_address();

        let mode_cfg = build_station_config(ssid, password)?;
        controller.set_config(&mode_cfg).ok()?;

        let mut device = SmoltcpWifiDevice(sta_iface);
        let mut iface_cfg = IfaceConfig::new(HardwareAddress::Ethernet(EthernetAddress(mac)));
        iface_cfg.random_seed = seed;
        let iface = NetInterface::new(iface_cfg, &mut device, smoltcp_now());

        // Alokasikan penyimpanan soket di heap agar ukuran stack frame tetap di bawah 1024 byte.
        let socket_storage: &'static mut [smoltcp::iface::SocketStorage<'static>] = Box::leak(
            vec![
                smoltcp::iface::SocketStorage::EMPTY,
                smoltcp::iface::SocketStorage::EMPTY,
            ]
            .into_boxed_slice(),
        );
        let mut sockets = SocketSet::new(socket_storage);
        let dhcp_handle = sockets.add(dhcpv4::Socket::new());
        let rx_buf: &'static mut [u8] = Box::leak(vec![0u8; TCP_BUF_SIZE].into_boxed_slice());
        let tx_buf: &'static mut [u8] = Box::leak(vec![0u8; TCP_BUF_SIZE].into_boxed_slice());
        let tcp_socket = tcp::Socket::new(
            tcp::SocketBuffer::new(rx_buf),
            tcp::SocketBuffer::new(tx_buf),
        );
        let tcp_handle = sockets.add(tcp_socket);

        let mut client = Self {
            controller,
            device,
            iface,
            sockets,
            dhcp_handle,
            tcp_handle,
            ssid,
            password,
            last_ip: None,
        };

        client.connect_initial();
        Some(client)
    }

    /// Melakukan koneksi awal ke Wi-Fi AP dan menunggu konfigurasi IPv4 DHCPv4 secara terbatas.
    fn connect_initial(&mut self) {
        emit_wifi_status("connecting", self.ssid);
        let connected = matches!(
            poll_future_with_timeout(self.controller.connect_async(), WIFI_CONNECT_TIMEOUT_MS),
            Some(Ok(_))
        );
        if !connected {
            emit_wifi_status("disconnected", "ap_timeout");
            return;
        }

        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(WIFI_CONNECT_TIMEOUT_MS) {
            self.poll_network();
            if self.last_ip.is_some() {
                break;
            }
            delay_ms(20);
        }
    }

    /// Memproses antrean paket `smoltcp` dan event sewa alamat DHCPv4 (**RFC 2131**).
    pub fn poll_network(&mut self) {
        if !self.controller.is_connected() {
            self.last_ip = None;
            return;
        }

        self.iface
            .poll(smoltcp_now(), &mut self.device, &mut self.sockets);

        let event = self
            .sockets
            .get_mut::<dhcpv4::Socket>(self.dhcp_handle)
            .poll();
        match event {
            Some(dhcpv4::Event::Configured(config)) => {
                self.iface.update_ip_addrs(|addrs| {
                    addrs.clear();
                    let _ = addrs.push(IpCidr::Ipv4(config.address));
                });
                if let Some(router) = config.router {
                    let _ = self.iface.routes_mut().add_default_ipv4_route(router);
                }
                let ip = config.address.address();
                if self.last_ip != Some(ip) {
                    self.last_ip = Some(ip);
                    let ip_str = format!("{ip}");
                    emit_wifi_status("connected", &ip_str);
                }
            }
            Some(dhcpv4::Event::Deconfigured) => {
                self.iface.update_ip_addrs(|addrs| addrs.clear());
                self.iface.routes_mut().remove_default_ipv4_route();
                self.last_ip = None;
                emit_wifi_status("disconnected", "dhcp_lost");
            }
            None => {}
        }
    }

    /// Mencoba menyambung ulang Wi-Fi secara singkat apabila koneksi sempat terputus.
    fn try_reconnect(&mut self) -> bool {
        if self.controller.is_connected() {
            return true;
        }
        if let Some(cfg) = build_station_config(self.ssid, self.password) {
            let _ = self.controller.set_config(&cfg);
        }
        matches!(
            poll_future_with_timeout(self.controller.connect_async(), HTTP_POST_TIMEOUT_MS),
            Some(Ok(_))
        )
    }

    /// Mengirimkan satu `Snapshot` sebagai permintaan **HTTP/1.1 POST** JSON ke Gateway Modul 2.
    ///
    /// Mengembalikan `Ok(status_code)` bila server menjawab `2xx` (RFC 9110), atau `Err(HttpSendError)`
    /// bila Wi-Fi terputus, belum mendapat IP DHCP, timeout, atau server mengembalikan error.
    pub fn post_snapshot(
        &mut self,
        host: &str,
        port_str: &str,
        path: &str,
        device_id: &str,
        snap: &Snapshot,
    ) -> Result<u16, HttpSendError> {
        let octets = parse_ipv4(host).ok_or(HttpSendError::InvalidTarget)?;
        let port = parse_port(port_str).ok_or(HttpSendError::InvalidTarget)?;

        if !self.try_reconnect() {
            return Err(HttpSendError::WifiDisconnected);
        }

        // Pastikan DHCP sempat terproses sebelum transaksi TCP.
        let dhcp_wait = Instant::now();
        while self.last_ip.is_none() && dhcp_wait.elapsed() < Duration::from_millis(500) {
            self.poll_network();
            delay_ms(10);
        }
        if self.last_ip.is_none() {
            return Err(HttpSendError::NoIpAddress);
        }

        let target = HttpTarget {
            host,
            port,
            path,
            device_id,
        };
        let payload = format_http_payload(target, snap);
        let remote_ip = IpAddress::Ipv4(Ipv4Address::from_octets(octets));
        let local_port = ephemeral_port_for(snap.cycle);

        {
            let socket = self.sockets.get_mut::<tcp::Socket>(self.tcp_handle);
            socket.abort();
            let cx = self.iface.context();
            if socket.connect(cx, (remote_ip, port), local_port).is_err() {
                return Err(HttpSendError::Timeout);
            }
        }

        let started = Instant::now();
        let mut sent_offset = 0usize;
        let bytes = payload.as_bytes();
        let mut resp_buf = [0u8; 256];
        let mut resp_len = 0usize;

        let result = loop {
            self.poll_network();

            let socket = self.sockets.get_mut::<tcp::Socket>(self.tcp_handle);
            if socket.can_send()
                && sent_offset < bytes.len()
                && let Ok(written) = socket.send_slice(&bytes[sent_offset..])
            {
                sent_offset += written;
            }

            if sent_offset >= bytes.len()
                && socket.can_recv()
                && resp_len < resp_buf.len()
                && let Ok(read) = socket.recv_slice(&mut resp_buf[resp_len..])
            {
                resp_len += read;
                if let Some(code) = parse_http_status(&resp_buf[..resp_len]) {
                    socket.close();
                    break if is_http_success(code) {
                        Ok(code)
                    } else {
                        Err(HttpSendError::HttpStatus(Some(code)))
                    };
                }
            }

            if sent_offset >= bytes.len() && !socket.may_recv() {
                let status = parse_http_status(&resp_buf[..resp_len]);
                break match status {
                    Some(code) if is_http_success(code) => Ok(code),
                    other => Err(HttpSendError::HttpStatus(other)),
                };
            }

            if !socket.is_active() && sent_offset < bytes.len() {
                break Err(HttpSendError::HttpStatus(None));
            }

            if started.elapsed() >= Duration::from_millis(HTTP_POST_TIMEOUT_MS) {
                socket.abort();
                break Err(HttpSendError::Timeout);
            }

            delay_ms(5);
        };

        self.poll_network();
        result
    }
}
