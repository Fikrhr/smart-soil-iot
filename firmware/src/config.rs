//! Konstanta konfigurasi kalibrasi, sampling, pewaktuan sensor, dan Wi-Fi HTTP pada ESP32.

// --- 1. Soil Moisture Kapasitif (DFRobot SEN0308 @ GPIO34 / ADC1) ---

/// Nilai ADC 12-bit (`0..=4095`) titik kering di udara untuk kalibrasi 2-titik SEN0308.
///
/// Referensi metode kalibrasi 2-titik kering/basah: DFRobot Wiki SKU `SEN0308`
/// (*Waterproof Capacitive Soil Moisture Sensor*); angka `2820` berasal dari pengukuran
/// kalibrasi langsung probe pada ESP32 (attenuation 11 dB).
pub const MOISTURE_DRY_RAW: u16 = 2820;

/// Nilai ADC 12-bit titik jenuh air (`100%`) untuk kalibrasi 2-titik SEN0308.
///
/// Sesuaikan ulang apabila pembacaan saat probe tercelup penuh di air berbeda dari `0`.
pub const MOISTURE_WET_RAW: u16 = 0;

/// Jumlah pembacaan ADC per siklus untuk filter median pada sensor Soil Moisture dan pH.
///
/// Pemilihan 16 sampel meredam *impulse noise* ADC ESP32 secara efektif sambil menjaga
/// waktu akuisisi singkat (`16 × 2 ms = 32 ms`).
pub const ADC_AVG_SAMPLES: usize = 16;

// --- 2. pH Tanah + Modul DMS (Sinyal @ GPIO35 / ADC1, Kontrol @ GPIO13, LED @ GPIO2) ---

/// Kemiringan (*slope*) regresi linear kalibrasi pH terhadap pembacaan ADC 10-bit (`0..=1023`).
///
/// Persamaan kalibrasi: `pH = PH_SLOPE * adc_10bit + PH_INTERCEPT`, diturunkan dari
/// kalibrasi 2-titik larutan buffer standar pH 4.0 dan pH 7.0 pada modul DMS analog.
pub const PH_SLOPE: f32 = -0.0233;

/// Titik potong (*intercept*) regresi linear kalibrasi pH pada skala ADC 10-bit.
pub const PH_INTERCEPT: f32 = 12.698;

/// Durasi fase pengukuran aktif modul DMS dalam milidetik (`10 detik`).
///
/// Probe pH tanah analog + DMS memerlukan waktu eksitasi & stabilisasi elektroda selama
/// ~10 detik (LED indikator D2 menyala) sebelum pembacaan ADC diambil pada detik ke-10.
pub const DMS_MEASURE_MS: u64 = 10_000;

/// Durasi fase jeda (*cooldown*) non-aktif modul DMS dalam milidetik (`3 detik`).
///
/// Pin kontrol DMS dikembalikan ke `HIGH` (non-aktif) di antara siklus ukur untuk mencegah
/// **polarisasi elektroda** dan **korosi elektrokimia (elektrolisis)** pada probe pH logam,
/// yang jika dialiri arus terus-menerus akan memicu *drift* pH dan memperpendek umur probe.
pub const DMS_COOLDOWN_MS: u64 = 3_000;

// --- 3. DS18B20 Suhu Tanah (GPIO4 / 1-Wire) ---

/// Waktu pemicuan konversi suhu DS18B20 (`8,5 detik` setelah fase ukur dimulai).
///
/// Referensi: **Datasheet DS18B20** (Maxim Integrated / Analog Devices) menyatakan waktu
/// konversi resolusi 12-bit maksimum adalah `750 ms`. Memicu pada `8_500 ms` memberi margin
/// `1_500 ms` (`> 750 ms`) agar konversi pasti selesai sebelum snapshot di detik ke-10.
pub const DS18B20_TRIGGER_AT_MS: u64 = 8_500;

// --- 4. NPK Serial Komposit (GPIO16 / UART2) ---

/// Kecepatan transmisi serial UART2 untuk modul sensor NPK (`9600 bps`, 8N1).
pub const NPK_BAUDRATE: u32 = 9_600;

/// Batas kedaluwarsa paket NPK terbaru dalam milidetik (`3 detik`) sebelum dianggap timeout.
pub const NPK_TIMEOUT_MS: u64 = 3_000;

// --- 5. Gravity TDS / EC Meter V1.0 (DFRobot SEN0244 @ GPIO32 / ADC1) ---

/// Tegangan referensi nominal ADC ESP32 (`3.3 V`) untuk konversi cacah 12-bit ke volt.
pub const ADC_VREF: f32 = 3.3;

/// Kapasitas *ring buffer* sampel TDS/EC selama fase ukur (`30` sampel).
///
/// Merujuk kode contoh resmi **DFRobot Gravity Analog TDS Sensor (SKU: SEN0244)**
/// yang mengumpulkan 30 titik sampel sebelum penyaringan statistik urutan.
pub const TDS_SAMPLE_COUNT: usize = 30;

/// Interval pengambilan satu sampel TDS/EC dalam milidetik (`100 ms`).
///
/// Selama fase ukur `10_000 ms`, buffer 30 sampel terisi penuh dan menyimpan 3 detik terakhir.
pub const TDS_SAMPLE_INTERVAL_MS: u64 = 100;

/// Jumlah *oversampling* ADC per satu titik sampel TDS/EC (`16x` rata-rata cepat)
/// untuk menekan noise kuantisasi ADC ESP32.
pub const TDS_ADC_OVERSAMPLING: usize = 16;

/// Jumlah sampel ekstrem yang dibuang di ujung bawah dan atas pada *trimmed mean* TDS/EC.
///
/// Membuang 6 sampel terendah dan 6 tertinggi dari 30 sampel (`20%` *trimmed mean*,
/// referensi: Tukey & McLaughlin, 1963; Wilcox, 2012) menyisakan 18 sampel tengah.
pub const TDS_TRIM_COUNT: usize = 6;

/// Koreksi *offset* tegangan deadzone bawah ADC ESP32 (`V_multimeter - V_esp32`, dalam Volt).
///
/// Diperoleh dari kalibrasi pembandingan tegangan aktual pin GPIO32 menggunakan multimeter.
pub const TDS_ADC_OFFSET_V: f32 = 0.107;

/// Suhu referensi baku kalibrasi konduktivitas listrik (`25.0 °C`).
///
/// Referensi: **DFRobot SEN0244 Wiki** dan standar pengukuran konduktivitas **ISO 7888**.
pub const TDS_DEFAULT_TEMP_C: f32 = 25.0;

/// Faktor kalibrasi sel (*K-value*) probe TDS/EC terhadap larutan standar konduktivitas.
///
/// Nilai `1.153` merupakan hasil kalibrasi empiris probe terhadap larutan referensi standar.
pub const TDS_K_VALUE: f32 = 1.153;

// --- 6. Konektivitas Wi-Fi & HTTP POST ke Gateway Modul 2 ---

/// SSID jaringan Wi-Fi yang dikonfigurasi saat kompilasi melalui `.cargo/esp-config.toml`.
///
/// Jika bernilai kosong (`""`), firmware berjalan dalam mode USB Serial saja tanpa
/// mengaktifkan koneksi Wi-Fi.
pub const WIFI_SSID: &str = match option_env!("WIFI_SSID") {
    Some(val) => val,
    None => "",
};

/// Kata sandi jaringan Wi-Fi yang dikonfigurasi melalui `.cargo/esp-config.toml`.
pub const WIFI_PASS: &str = match option_env!("WIFI_PASS") {
    Some(val) => val,
    None => "",
};

/// Alamat IPv4 server Gateway Modul 2 tujuan pengiriman HTTP POST.
pub const M2_HOST: &str = match option_env!("M2_HOST") {
    Some(val) => val,
    None => "192.168.1.100",
};

/// Nomor port TCP server Gateway Modul 2 dalam bentuk string konfigurasi build.
pub const M2_PORT_STR: &str = match option_env!("M2_PORT") {
    Some(val) => val,
    None => "8080",
};

/// Path endpoint HTTP POST pada Gateway Modul 2.
pub const M2_PATH: &str = match option_env!("M2_PATH") {
    Some(val) => val,
    None => "/api/v1/m2/snapshot",
};

/// Identitas unik perangkat ESP32 pada header `X-Device-Id` untuk registrasi Modul 2.
pub const DEVICE_ID: &str = match option_env!("DEVICE_ID") {
    Some(val) => val,
    None => "esp32-gambut-01",
};

/// Batas waktu koneksi awal Wi-Fi & perolehan DHCP saat booting (`8 detik`).
pub const WIFI_CONNECT_TIMEOUT_MS: u64 = 8_000;

/// Batas waktu transaksi HTTP POST per snapshot (`5 detik`) agar tetap andal pada kondisi
/// sinyal Wi-Fi lemah tanpa memblokir loop sensor secara permanen.
///
/// Referensi:
/// - **RFC 6298 Section 2.1 & 5.5** (*Computing TCP's Retransmission Timer*): RTO awal TCP
///   baku adalah `1 detik` dengan *exponential backoff* (`1 s + 2 s = 3 s` untuk 2 kali
///   retransmisi paket hilang). Batas `5_000 ms` memberi margin aman untuk menyelesaikan
///   ARP + *3-way handshake* TCP + respons HTTP pada sinyal Wi-Fi fluktuatif.
/// - **Espressif ESP-IDF `esp_http_client`**: menggunakan nilai bawaan `timeout_ms = 5000`
///   (`5 detik`) sebagai standar batas waktu transaksi HTTP pada perangkat ESP32.
pub const HTTP_POST_TIMEOUT_MS: u64 = 5_000;
