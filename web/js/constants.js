/* Konstanta konfigurasi immutable (Object.freeze) untuk Smart Soil IoT. */

export const THEME_KEY = "soil-theme";
export const LIVE_KEY = "soil-live";
export const LIVE_INTERVAL_MS = 5000;

export const PARAM = Object.freeze({
  moisture: Object.freeze({
    label: "Kelembapan Tanah", short: "Kelembapan", unit: "%", dec: 1,
    field: "moisture_pct", color: "#16a34a",
    lowWarn: 55, lowBad: 40, highWarn: 80, highBad: 90,
  }),
  temperature: Object.freeze({
    label: "Suhu Tanah", short: "Suhu", unit: "\u00b0C", dec: 1,
    field: "temperature_c", color: "#e07b18",
    lowWarn: null, lowBad: null, highWarn: 31, highBad: 35,
  }),
  npk: Object.freeze({
    label: "NPK Tanah", short: "NPK", unit: "%", dec: 1,
    field: "npk_pct", color: "#0d9488",
    lowWarn: 33.3, lowBad: null, highWarn: 66.6, highBad: null,
  }),
  ph: Object.freeze({
    label: "pH Tanah", short: "pH", unit: "", dec: 2,
    field: "ph", color: "#7c5836",
    lowWarn: null, lowBad: null, highWarn: 5, highBad: 6,
  }),
  ec: Object.freeze({
    label: "EC Tanah", short: "EC", unit: "mS/cm", dec: 2,
    field: "ec_ms_cm", color: "#2563eb",
    lowWarn: null, lowBad: null, highWarn: 1.5, highBad: 3,
  }),
});

export const PARAM_KEYS = Object.freeze(Object.keys(PARAM));

export const M4_PARAM_ORDER = Object.freeze(["moisture", "ph", "ec", "temperature", "npk"]);

export const M4_PARAM = Object.freeze({
  moisture: Object.freeze({
    label: "Kelembapan", unit: "%", slopeUnit: "%/jam", dec: 1, field: "moisture_pct",
    min: 20, max: 100, warnLow: 45, warnHigh: 75, badLow: 25, badHigh: 85,
  }),
  ph: Object.freeze({
    label: "pH Tanah", unit: "", slopeUnit: "pH/jam", dec: 2, field: "ph",
    min: 2.5, max: 7.0, warnLow: 3.5, warnHigh: 5.5, badLow: 3.0, badHigh: 6.5,
  }),
  ec: Object.freeze({
    label: "EC Tanah", unit: "mS/cm", slopeUnit: "mS/cm/jam", dec: 2, field: "ec_ms_cm",
    min: 0.0, max: 3.5, warnLow: null, warnHigh: 1.5, badLow: null, badHigh: 3.0,
  }),
  temperature: Object.freeze({
    label: "Suhu Tanah", unit: "\u00b0C", slopeUnit: "\u00b0C/jam", dec: 1, field: "temperature_c",
    min: 18, max: 40, warnLow: null, warnHigh: 32, badLow: null, badHigh: 36,
  }),
  npk: Object.freeze({
    label: "NPK Tanah", unit: "%", slopeUnit: "%/jam", dec: 1, field: "npk_pct",
    min: 0, max: 100, warnLow: 33.3, warnHigh: 66.6, badLow: 15, badHigh: 85,
  }),
});

export const MAX_RANGE_DAYS = 366;
export const MAX_RANGE_MS = MAX_RANGE_DAYS * 24 * 3600 * 1000;
export const DEFAULT_RANGE_HOURS = 24;
export const ALERT_RANGE_DAYS = 365;

/* Ambang indikator kualitas data pada halaman Status Perangkat (persen). */
export const SUSPECT_LIMIT = 10;
export const UNUSABLE_LIMIT = 20;

export const RANGE_PRESETS = Object.freeze([
  Object.freeze({ key: "6h", label: "6 Jam", hours: 6 }),
  Object.freeze({ key: "24h", label: "24 Jam", hours: 24 }),
  Object.freeze({ key: "7d", label: "7 Hari", hours: 7 * 24 }),
  Object.freeze({ key: "30d", label: "30 Hari", hours: 30 * 24 }),
  Object.freeze({ key: "90d", label: "90 Hari", hours: 90 * 24 }),
  Object.freeze({ key: "1y", label: "1 Tahun", hours: 365 * 24 }),
  Object.freeze({ key: "custom", label: "Kustom", hours: null }),
]);

export const ALERT_PRESETS = Object.freeze([
  Object.freeze({ key: "24h", label: "24J", hours: 24 }),
  Object.freeze({ key: "7d", label: "7H", hours: 7 * 24 }),
  Object.freeze({ key: "30d", label: "30H", hours: 30 * 24 }),
  Object.freeze({ key: "1y", label: "1T", hours: 365 * 24 }),
]);

export const TAB_GROUPS = Object.freeze([
  Object.freeze({ key: "monitor", label: "Pemantauan" }),
  Object.freeze({ key: "analytics", label: "Analitik & Aksi" }),
  Object.freeze({ key: "manage", label: "Manajemen" }),
]);

export const GROWTH_STAGES = Object.freeze([
  Object.freeze({ key: "seedling", label: "Seedling (Bibit)" }),
  Object.freeze({ key: "vegetative", label: "Vegetative (Pertumbuhan)" }),
  Object.freeze({ key: "flowering", label: "Flowering (Berbunga)" }),
  Object.freeze({ key: "fruiting", label: "Fruiting (Berbuah)" }),
  Object.freeze({ key: "harvest", label: "Harvest (Panen)" }),
]);

export const EXPERT_SUB_TABS = Object.freeze([
  Object.freeze({ key: "overview", label: "Tanaman & Rekomendasi" }),
  Object.freeze({ key: "plants", label: "Katalog Tanaman" }),
  Object.freeze({ key: "rules", label: "Aturan Perlakuan" }),
  Object.freeze({ key: "plots", label: "Filter Petak" }),
]);

export const EXPERT_PRIORITY = Object.freeze({
  low: Object.freeze({ cls: "ok", text: "Rendah" }),
  normal: Object.freeze({ cls: "warn", text: "Normal" }),
  urgent: Object.freeze({ cls: "bad", text: "Mendesak" }),
});

export const TABS = Object.freeze([
  Object.freeze({
    key: "ringkasan",
    group: "monitor",
    label: "Ringkasan",
    icon: "LayoutDashboard",
  }),
  Object.freeze({
    key: "detail",
    group: "monitor",
    label: "Detail Perangkat",
    icon: "Cpu",
  }),
  Object.freeze({
    key: "banding",
    group: "monitor",
    label: "Perbandingan",
    icon: "BarChart3",
  }),
  Object.freeze({
    key: "status",
    group: "monitor",
    label: "Status Sensor",
    icon: "Activity",
  }),
  Object.freeze({
    key: "analisis",
    group: "analytics",
    label: "Analisis & Rekomendasi",
    icon: "TrendingUp",
  }),
  Object.freeze({
    key: "pakar",
    group: "analytics",
    label: "Sistem Pakar",
    icon: "Sprout",
  }),
  Object.freeze({
    key: "peringatan",
    group: "analytics",
    label: "Peringatan",
    icon: "Bell",
  }),
  Object.freeze({
    key: "plugins",
    group: "manage",
    label: "Plugin Manager",
    icon: "Blocks",
  }),
  Object.freeze({
    key: "perangkat_m2",
    group: "manage",
    label: "Kontrol & Perangkat",
    roles: Object.freeze(["Admin", "Operator"]),
    icon: "SlidersHorizontal",
  }),
  Object.freeze({
    key: "pengguna_m2",
    group: "manage",
    label: "Pengguna & Peran",
    roles: Object.freeze(["Admin"]),
    icon: "Users",
  }),
]);

export const DEV_COLORS = Object.freeze([
  "#2f7d4f", "#2563eb", "#0d9488", "#65a30d", "#7c3aed", "#b45309",
]);

export const STATUS = Object.freeze({
  online: Object.freeze({ cls: "ok", text: "Online" }),
  stale: Object.freeze({ cls: "warn", text: "Tertunda" }),
  offline: Object.freeze({ cls: "bad", text: "Offline" }),
  no_data: Object.freeze({ cls: "none", text: "Belum ada data" }),
});

export const QUALITY_LABEL = Object.freeze({
  good: Object.freeze({ cls: "ok", text: "Valid" }),
  suspect: Object.freeze({ cls: "warn", text: "Mencurigakan" }),
  bad: Object.freeze({ cls: "bad", text: "Rusak" }),
  calibrating: Object.freeze({ cls: "info", text: "Kalibrasi" }),
});

export const NPK_CAT = Object.freeze({
  too_little: Object.freeze({ cls: "warn", text: "NPK Kurang" }),
  ideal: Object.freeze({ cls: "ok", text: "NPK Ideal" }),
  too_much: Object.freeze({ cls: "bad", text: "NPK Berlebih" }),
});

export const ALERT_LEVEL = Object.freeze({
  info: Object.freeze({ cls: "info", text: "Info" }),
  warning: Object.freeze({ cls: "warn", text: "Waspada" }),
  critical: Object.freeze({ cls: "bad", text: "Bahaya" }),
});

export const TREND_TXT = Object.freeze({
  rising: Object.freeze({ cls: "rising", text: "Naik", icon: "\u25b2" }),
  falling: Object.freeze({ cls: "falling", text: "Turun", icon: "\u25bc" }),
  stable: Object.freeze({ cls: "stable", text: "Stabil", icon: "\u2192" }),
});

export const EMPTY_HEALTH = Object.freeze({
  status: "no_data", last_seen: null, sample_count: 0,
  unusable_ratio: 0, suspect_ratio: 0, gap_count: 0, score: 0,
});
