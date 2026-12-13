//! Mesin status fungsional murni (*pure state machine*) untuk penjadwalan siklus
//! pengukuran 10 detik dan jeda (*cooldown*) 3 detik tanpa efek samping I/O.

use crate::config::{
    DMS_COOLDOWN_MS, DMS_MEASURE_MS, DS18B20_TRIGGER_AT_MS, TDS_SAMPLE_INTERVAL_MS,
};

/// Fase operasional siklus pembacaan node sensor tanah.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Fase pengukuran aktif (`DMS_MEASURE_MS = 10 detik`): DMS aktif (`LOW`),
    /// sampling periodik TDS/EC tiap `100 ms`, pemicuan DS18B20 pada detik ke-8,5,
    /// dan pengambilan snapshot pada detik ke-10.
    Measuring {
        /// Detik progres terakhir yang sudah dipancarkan ke serial.
        last_progress_s: u32,
        /// Penanda apakah perintah konversi suhu DS18B20 sudah dipicu pada siklus ini.
        ds18b20_triggered: bool,
        /// Penanda apakah sensor DS18B20 merespons *presence pulse* dan siap dibaca.
        ds18b20_ready: bool,
    },
    /// Fase jeda non-aktif (`DMS_COOLDOWN_MS = 3 detik`) setelah snapshot diambil.
    ///
    /// **Mengapa `Cooldown` diperlukan?**
    /// Pada akhir `Measuring`, pin kontrol DMS dimatikan (`HIGH`) selama 3 detik sebelum
    /// siklus berikutnya dimulai. Jeda depolarisasi ini mencegah polarisasi elektroda dan
    /// korosi elektrokimia (elektrolisis) pada probe pH tanah analog akibat eksitasi DC
    /// terus-menerus, sehingga menjaga stabilitas bacaan dan umur pakai probe.
    Cooldown,
}

/// State imutabel penjadwal siklus pengukuran; setiap transisi menghasilkan salinan baru.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CycleState {
    /// Nomor urut siklus pengukuran (dimulai dari `1`).
    pub cycle: u32,
    /// Durasi total fase pengukuran dalam satuan detik (`DMS_MEASURE_MS / 1000`).
    pub total_s: u32,
    /// Fase aktif saat ini (`Measuring` atau `Cooldown`).
    pub phase: Phase,
}

/// Daftar aksi efek samping (*side effects*) yang dideskripsikan sebagai data murni
/// untuk dieksekusi oleh *Imperative Shell* di `bin/main.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepActions {
    /// Reset timer awal fase (`phase_started = Instant::now()`).
    pub reset_phase_timer: bool,
    /// Ambil satu sampel TDS/EC (16x *oversampling*).
    pub sample_tds: bool,
    /// Reset timer interval sampling TDS/EC (`last_tds_sample = Instant::now()`).
    pub reset_tds_timer: bool,
    /// Kirim perintah mulai konversi suhu (`0x44`) ke DS18B20.
    pub trigger_ds18b20: bool,
    /// Baca hasil konversi suhu scratchpad DS18B20 saat snapshot.
    pub read_ds18b20: bool,
    /// Event progres `(cycle, elapsed_s, total_s)` yang perlu dicetak jika ada.
    pub progress: Option<(u32, u32, u32)>,
    /// Ambil snapshot seluruh 5 sensor dan pancarkan JSON.
    pub take_snapshot: bool,
    /// Mulai siklus pengukuran baru (aktifkan DMS & reset buffer TDS/EC).
    pub start_measurement: bool,
}

impl StepActions {
    /// Mengembalikan `StepActions` kosong tanpa aksi efek samping apa pun.
    pub const fn none() -> Self {
        Self {
            reset_phase_timer: false,
            sample_tds: false,
            reset_tds_timer: false,
            trigger_ds18b20: false,
            read_ds18b20: false,
            progress: None,
            take_snapshot: false,
            start_measurement: false,
        }
    }
}

impl CycleState {
    /// Membentuk state awal pada siklus ke-1 fase `Phase::Measuring`.
    pub const fn initial() -> Self {
        Self {
            cycle: 1,
            total_s: (DMS_MEASURE_MS / 1_000) as u32,
            phase: Phase::Measuring {
                last_progress_s: 0,
                ds18b20_triggered: false,
                ds18b20_ready: false,
            },
        }
    }

    /// Mengembalikan salinan `CycleState` baru dengan status kesiapan DS18B20 diperbarui
    /// secara imutabel (hanya berpengaruh saat fase `Phase::Measuring`).
    pub const fn with_ds18b20_ready(self, ready: bool) -> Self {
        match self.phase {
            Phase::Measuring {
                last_progress_s,
                ds18b20_triggered,
                ..
            } => Self {
                phase: Phase::Measuring {
                    last_progress_s,
                    ds18b20_triggered,
                    ds18b20_ready: ready,
                },
                ..self
            },
            Phase::Cooldown => self,
        }
    }

    /// Memeriksa apakah sensor DS18B20 pada state saat ini siap dibaca.
    pub const fn can_read_ds18b20(&self) -> bool {
        match self.phase {
            Phase::Measuring { ds18b20_ready, .. } => ds18b20_ready,
            Phase::Cooldown => false,
        }
    }
}

/// Menghitung transisi murni selama fase `Phase::Measuring`.
fn step_measuring(
    state: CycleState,
    last_progress_s: u32,
    ds18b20_triggered: bool,
    ds18b20_ready: bool,
    phase_elapsed_ms: u64,
    tds_elapsed_ms: u64,
) -> (CycleState, StepActions) {
    let sample_tds = tds_elapsed_ms >= TDS_SAMPLE_INTERVAL_MS;

    if phase_elapsed_ms >= DMS_MEASURE_MS {
        let next_state = CycleState {
            phase: Phase::Cooldown,
            ..state
        };
        let actions = StepActions {
            reset_phase_timer: true,
            sample_tds,
            reset_tds_timer: sample_tds,
            read_ds18b20: ds18b20_ready,
            take_snapshot: true,
            ..StepActions::none()
        };
        return (next_state, actions);
    }

    let trigger_ds18b20 = !ds18b20_triggered && phase_elapsed_ms >= DS18B20_TRIGGER_AT_MS;
    let elapsed_s = (phase_elapsed_ms / 1_000) as u32;
    let (next_progress_s, progress) = if elapsed_s > last_progress_s && elapsed_s < state.total_s {
        (elapsed_s, Some((state.cycle, elapsed_s, state.total_s)))
    } else {
        (last_progress_s, None)
    };

    let next_state = CycleState {
        phase: Phase::Measuring {
            last_progress_s: next_progress_s,
            ds18b20_triggered: ds18b20_triggered || trigger_ds18b20,
            ds18b20_ready,
        },
        ..state
    };
    let actions = StepActions {
        sample_tds,
        reset_tds_timer: sample_tds,
        trigger_ds18b20,
        progress,
        ..StepActions::none()
    };
    (next_state, actions)
}

/// Menghitung transisi murni selama fase `Phase::Cooldown` (jeda depolarisasi probe pH).
fn step_cooldown(state: CycleState, phase_elapsed_ms: u64) -> (CycleState, StepActions) {
    if phase_elapsed_ms >= DMS_COOLDOWN_MS {
        let next_cycle = state.cycle.wrapping_add(1);
        let next_state = CycleState {
            cycle: next_cycle,
            total_s: state.total_s,
            phase: Phase::Measuring {
                last_progress_s: 0,
                ds18b20_triggered: false,
                ds18b20_ready: false,
            },
        };
        let actions = StepActions {
            reset_phase_timer: true,
            reset_tds_timer: true,
            progress: Some((next_cycle, 0, state.total_s)),
            start_measurement: true,
            ..StepActions::none()
        };
        (next_state, actions)
    } else {
        (state, StepActions::none())
    }
}

/// Transisi state murni (*pure state transition*) untuk penjadwalan siklus pengukuran
/// (`Measuring`) dan jeda istirahat probe (`Cooldown`).
///
/// Mengembalikan pasangan `(CycleStateBaru, StepActions)` tanpa menyentuh perangkat keras
/// sehingga logika penjadwalan terpisah sepenuhnya dari I/O.
pub fn step_cycle(
    state: CycleState,
    phase_elapsed_ms: u64,
    tds_elapsed_ms: u64,
) -> (CycleState, StepActions) {
    match state.phase {
        Phase::Measuring {
            last_progress_s,
            ds18b20_triggered,
            ds18b20_ready,
        } => step_measuring(
            state,
            last_progress_s,
            ds18b20_triggered,
            ds18b20_ready,
            phase_elapsed_ms,
            tds_elapsed_ms,
        ),
        Phase::Cooldown => step_cooldown(state, phase_elapsed_ms),
    }
}
