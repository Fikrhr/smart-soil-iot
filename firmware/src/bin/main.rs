//! Titik masuk (*Imperative Shell*) firmware ESP32 untuk 5 sensor tanah gambut Modul 1.
//!
//! Seluruh logika penjadwalan (`cycle::step_cycle`), penyaringan (`filter`), konversi fisika
//! (`sensors::*::raw_to_*` / `parse_*`), serialisasi NDJSON (`protocol::Display`), dan
//! penyusunan HTTP POST (`http::HttpPostRequest`) dipisah sebagai **Functional Core** murni.
//! File ini membungkus inisialisasi peripheral `esp-hal`, Wi-Fi `esp-radio`, dan loop utama.

#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use esp_alloc as _;
use esp_backtrace as _;
use esp_hal::Blocking;
use esp_hal::analog::adc::{Adc, AdcConfig, Attenuation};
use esp_hal::clock::CpuClock;
use esp_hal::gpio::{Level, Output, OutputConfig};
use esp_hal::main;
use esp_hal::peripherals::{
    ADC1, GPIO2, GPIO4, GPIO13, GPIO16, GPIO17, GPIO32, GPIO34, GPIO35, UART2,
};
use esp_hal::rng::Rng;
use esp_hal::time::Instant;
use esp_hal::timer::timg::TimerGroup;
use esp_hal::uart::{Config as UartConfig, Uart};

use esp32_firmware::config::{
    DEVICE_ID, M2_HOST, M2_PATH, M2_PORT_STR, NPK_BAUDRATE, WIFI_PASS, WIFI_SSID,
};
use esp32_firmware::cycle::{CycleState, StepActions, step_cycle};
use esp32_firmware::protocol::{
    Snapshot, emit_http_status, emit_progress, emit_snapshot, emit_wifi_status,
};
use esp32_firmware::sensors::{
    moisture::MoistureSensor, npk::NpkSensor, ph_dms::PhDmsSensor, tds_ec::TdsEcSensor,
    temperature::Ds18b20Sensor,
};
use esp32_firmware::wifi::{HttpSendError, WifiHttpClient};

esp_bootloader_esp_idf::esp_app_desc!();

/// Bundel seluruh lima sensor tanah Modul 1 beserta peripheral `ADC1` bersama.
///
/// **Mengapa `ADC1` dipegang bersama?**
/// Tiga sensor analog (`Soil Moisture @ D34`, `pH + DMS @ D35`, dan `TDS/EC @ D32`)
/// secara fisik terhubung ke unit `ADC1` yang sama di chip ESP32 (aman dipakai bersama
/// Wi-Fi aktif karena Wi-Fi hanya memblokir `ADC2`). Aturan *ownership* Rust mengharuskan
/// satu instance `Adc<ADC1>` dipinjam bergantian saat membaca tiap sensor.
struct SoilSensorRig<'d> {
    /// Unit konverter analog-ke-digital `ADC1` bersama (D34, D35, D32).
    adc1: Adc<'d, ADC1<'d>, Blocking>,
    /// 1. Sensor Soil Moisture kapasitif (`DFRobot SEN0308 @ GPIO34`).
    moisture: MoistureSensor<'d>,
    /// 2. Sensor Suhu Tanah digital (`DS18B20 1-Wire @ GPIO4`).
    temperature: Ds18b20Sensor<'d>,
    /// 3. Sensor NPK Serial komposit (`UART2 9600 bps @ GPIO16 RX2`).
    npk: Option<NpkSensor<'d>>,
    /// 4. Sensor pH Tanah + Modul DMS (`GPIO35 ADC`, `GPIO13 DMS`, `GPIO2 LED`).
    ph_dms: PhDmsSensor<'d>,
    /// 5. Sensor Gravity TDS/EC V1.0 (`DFRobot SEN0244 @ GPIO32`).
    tds_ec: TdsEcSensor<'d>,
}

/// Kumpulan pin dan peripheral yang dialokasikan khusus untuk kelima sensor tanah.
struct SensorPins<'d> {
    /// Unit ADC1 bersama untuk sensor Soil Moisture, pH, dan TDS/EC.
    adc1: ADC1<'d>,
    /// Pin analog Soil Moisture `SEN0308` (`D34`).
    moisture_gpio34: GPIO34<'d>,
    /// Pin analog pH tanah `DMS` (`D35`).
    ph_gpio35: GPIO35<'d>,
    /// Pin analog `Gravity TDS/EC SEN0244` (`D32`).
    tds_gpio32: GPIO32<'d>,
    /// Pin 1-Wire suhu tanah `DS18B20` (`D4`).
    temp_gpio4: GPIO4<'d>,
    /// Peripheral `UART2` untuk komunikasi serial NPK (`9600 bps`).
    uart2: UART2<'d>,
    /// Pin RX2 penerima data serial sensor NPK (`D16`).
    npk_rx_gpio16: GPIO16<'d>,
    /// Pin TX2 pasangan UART2 (`D17`).
    npk_tx_gpio17: GPIO17<'d>,
    /// Pin kontrol aktif-LOW modul DMS pH (`D13`).
    dms_gpio13: GPIO13<'d>,
    /// Pin LED biru built-in indikator siklus ukur pH (`D2`).
    led_gpio2: GPIO2<'d>,
}

impl<'d> SoilSensorRig<'d> {
    /// Menginisialisasi peripheral `ADC1` bersama dan kelima modul sensor tanah sesuai peta pin.
    fn init(pins: SensorPins<'d>) -> Self {
        // Konfigurasi ADC1 bersama (attenuation 11 dB -> rentang penuh hingga ~3.3 V)
        let mut adc1_config = AdcConfig::new();
        let moisture_pin = adc1_config.enable_pin(pins.moisture_gpio34, Attenuation::_11dB);
        let ph_pin = adc1_config.enable_pin(pins.ph_gpio35, Attenuation::_11dB);
        let tds_pin = adc1_config.enable_pin(pins.tds_gpio32, Attenuation::_11dB);
        let adc1 = Adc::new(pins.adc1, adc1_config);

        // 1. Soil Moisture (D34)
        let moisture = MoistureSensor::new(moisture_pin);

        // 2. Suhu Tanah DS18B20 (D4 / 1-Wire)
        let temperature = Ds18b20Sensor::new(pins.temp_gpio4);

        // 3. NPK Serial (D16 / UART2 9600 bps)
        let npk = Uart::new(
            pins.uart2,
            UartConfig::default().with_baudrate(NPK_BAUDRATE),
        )
        .ok()
        .map(|uart| NpkSensor::new(uart.with_rx(pins.npk_rx_gpio16).with_tx(pins.npk_tx_gpio17)));

        // 4. pH Tanah + Modul DMS (D35 sinyal, D13 kontrol aktif-LOW, D2 LED indikator)
        let dms_out = Output::new(pins.dms_gpio13, Level::High, OutputConfig::default());
        let led_out = Output::new(pins.led_gpio2, Level::Low, OutputConfig::default());
        let ph_dms = PhDmsSensor::new(ph_pin, dms_out, led_out);

        // 5. Gravity TDS / EC Meter (D32)
        let tds_ec = TdsEcSensor::new(tds_pin);

        Self {
            adc1,
            moisture,
            temperature,
            npk,
            ph_dms,
            tds_ec,
        }
    }

    /// Memulai siklus pengukuran baru: mengaktifkan eksitasi DMS pH dan mereset buffer TDS/EC.
    fn start_measurement(&mut self) {
        self.ph_dms.start_measurement();
        self.tds_ec.reset_samples();
    }

    /// Menguras byte masuk UART2 untuk sensor NPK secara non-blocking.
    fn poll_npk(&mut self) {
        if let Some(sensor) = self.npk.as_mut() {
            sensor.poll();
        }
    }

    /// Mengambil 1 sampel oversampling 16x untuk sensor TDS/EC (`SEN0244 @ D32`).
    fn sample_tds_ec(&mut self) {
        self.tds_ec.sample_once(&mut self.adc1);
    }

    /// Memicu konversi suhu internal pada sensor `DS18B20` (`GPIO4`).
    fn trigger_temperature(&mut self) -> bool {
        self.temperature.start_conversion()
    }

    /// Membaca kelima sensor secara berurutan pada detik ke-10 untuk membentuk satu `Snapshot`:
    /// 1. **pH** (`read_and_stop` — baca ADC D35 lalu langsung matikan DMS masuk cooldown).
    /// 2. **Temperature** (`DS18B20` — baca scratchpad 9-byte & validasi CRC-8).
    /// 3. **Moisture** (`SEN0308` — median 16 sampel ADC D34).
    /// 4. **TDS/EC** (`SEN0244` — trimmed mean 30 sampel + kompensasi suhu dari DS18B20).
    /// 5. **NPK** (`UART2` — ambil paket `*kode,nilai#` terbaru dalam batas timeout 3 detik).
    fn take_snapshot(&mut self, cycle: u32, read_ds18b20: bool) -> Snapshot {
        let ph = self.ph_dms.read_and_stop(&mut self.adc1);
        let temperature = if read_ds18b20 {
            self.temperature.read_temperature()
        } else {
            None
        };
        let moisture = self.moisture.read(&mut self.adc1);
        let tds_ec = self
            .tds_ec
            .compute(&mut self.adc1, temperature.map(|t| t.celsius));
        let npk = self.npk.as_mut().and_then(|sensor| {
            sensor.poll();
            sensor.latest_fresh()
        });

        Snapshot {
            cycle,
            moisture,
            temperature,
            npk,
            ph,
            tds_ec,
        }
    }
}

/// Mengirim snapshot lewat HTTP POST pada awal fase `Cooldown` (ketika pembacaan ADC & 1-Wire
/// sudah selesai agar lonjakan arus TX Wi-Fi tidak memengaruhi pembacaan analog).
fn send_snapshot_http(wifi: &mut Option<WifiHttpClient<'_>>, snap: &Snapshot) {
    let Some(client) = wifi.as_mut() else {
        return;
    };

    match client.post_snapshot(M2_HOST, M2_PORT_STR, M2_PATH, DEVICE_ID, snap) {
        Ok(code) => emit_http_status(snap.cycle, "ok", Some(code), M2_PATH),
        Err(HttpSendError::HttpStatus(code)) => {
            emit_http_status(snap.cycle, "rejected", code, M2_PATH)
        }
        Err(err) => emit_http_status(snap.cycle, "error", None, err.as_str()),
    }
}

/// Mengeksekusi seluruh aksi efek samping (`StepActions`) yang diputuskan fungsi murni
/// `step_cycle`, lalu mengembalikan `CycleState` dan pewaktu terbaru.
fn execute_actions(
    rig: &mut SoilSensorRig<'_>,
    wifi: &mut Option<WifiHttpClient<'_>>,
    next_state: CycleState,
    actions: StepActions,
    phase_started: Instant,
    last_tds_sample: Instant,
) -> (CycleState, Instant, Instant) {
    if actions.sample_tds {
        rig.sample_tds_ec();
    }
    let next_tds_sample = if actions.reset_tds_timer {
        Instant::now()
    } else {
        last_tds_sample
    };

    let state = if actions.trigger_ds18b20 {
        let ready = rig.trigger_temperature();
        next_state.with_ds18b20_ready(ready)
    } else {
        next_state
    };

    if let Some((cycle, elapsed_s, total_s)) = actions.progress {
        emit_progress(cycle, elapsed_s, total_s);
    }

    if actions.take_snapshot {
        let snap = rig.take_snapshot(state.cycle, actions.read_ds18b20);
        emit_snapshot(&snap);
        send_snapshot_http(wifi, &snap);
    }

    if actions.start_measurement {
        rig.start_measurement();
    }

    let next_phase_started = if actions.reset_phase_timer {
        Instant::now()
    } else {
        phase_started
    };

    (state, next_phase_started, next_tds_sample)
}

#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[main]
fn main() -> ! {
    // 80 MHz (default): hemat daya saat OTG HP sekaligus cukup untuk driver Wi-Fi & 5 sensor.
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::default());
    let peripherals = esp_hal::init(config);

    // Alokasi heap 100 KB untuk driver Wi-Fi STA (`esp-radio` butuh ~47-57 KB) & buffer TCP `smoltcp`.
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 64 * 1024);
    esp_alloc::heap_allocator!(size: 36 * 1024);

    // Mulai penjadwal preemptive `esp-rtos` pada TIMG1 agar TIMG0 (basis LACT `Instant::now()`)
    // tetap terisolasi penuh untuk pewaktuan mikrodetik 1-Wire DS18B20.
    let timg1 = TimerGroup::new(peripherals.TIMG1);
    esp_rtos::start(timg1.timer0, peripherals.FROM_CPU_INTR0);

    let rng = Rng::new();
    let seed = ((rng.random() as u64) << 32) | (rng.random() as u64);

    // Inisialisasi Wi-Fi Station jika `WIFI_SSID` dikonfigurasi; jika kosong, jalan mode Serial saja.
    let mut wifi = if WIFI_SSID.is_empty() {
        emit_wifi_status("disabled", "wifi_ssid_empty");
        None
    } else {
        WifiHttpClient::init(peripherals.WIFI, WIFI_SSID, WIFI_PASS, seed)
    };

    // Inisialisasi kelima sensor tanah (Moisture, Temperature, NPK, pH+DMS, TDS/EC)
    let mut rig = SoilSensorRig::init(SensorPins {
        adc1: peripherals.ADC1,
        moisture_gpio34: peripherals.GPIO34,
        ph_gpio35: peripherals.GPIO35,
        tds_gpio32: peripherals.GPIO32,
        temp_gpio4: peripherals.GPIO4,
        uart2: peripherals.UART2,
        npk_rx_gpio16: peripherals.GPIO16,
        npk_tx_gpio17: peripherals.GPIO17,
        dms_gpio13: peripherals.GPIO13,
        led_gpio2: peripherals.GPIO2,
    });

    // Mulai siklus pengukuran #1
    let mut state = CycleState::initial();
    rig.start_measurement();
    emit_progress(state.cycle, 0, state.total_s);

    let mut phase_started = Instant::now();
    let mut last_tds_sample = phase_started;

    // Loop event-driven: Rust no_std tidak menjamin Tail Call Optimization sehingga memakai `loop`
    loop {
        rig.poll_npk();
        if let Some(client) = wifi.as_mut() {
            client.poll_network();
        }

        let (next_state, actions) = step_cycle(
            state,
            phase_started.elapsed().as_millis(),
            last_tds_sample.elapsed().as_millis(),
        );

        let (updated_state, updated_phase, updated_tds) = execute_actions(
            &mut rig,
            &mut wifi,
            next_state,
            actions,
            phase_started,
            last_tds_sample,
        );
        state = updated_state;
        phase_started = updated_phase;
        last_tds_sample = updated_tds;
    }
}
