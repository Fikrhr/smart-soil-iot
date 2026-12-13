/* Fungsi murni (Functional Core): bebas side-effect DOM/HTTP sehingga mudah diuji. */

import {
  ALERT_LEVEL,
  M4_PARAM,
  NPK_CAT,
  PARAM,
  QUALITY_LABEL,
  RANGE_PRESETS,
  STATUS,
  TREND_TXT,
} from "./constants.js";

export function isNum(value) {
  return typeof value === "number" && Number.isFinite(value);
}

export function formatNumber(value, dec) {
  if (!isNum(value)) return "\u2014";
  const digits = isNum(dec) ? dec : 2;
  return value.toLocaleString("id-ID", {
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  });
}

export function formatSigned(value, dec) {
  if (!isNum(value)) return "\u2014";
  return (value > 0 ? "+" : "") + formatNumber(value, dec);
}

export function formatValue(key, value) {
  const cfg = PARAM[key];
  if (!cfg) return "\u2014";
  const text = formatNumber(value, cfg.dec);
  if (text === "\u2014") return text;
  return cfg.unit ? text + " " + cfg.unit : text;
}

export function formatArea(value) {
  return isNum(value) ? formatNumber(value, 2) + " ha" : "\u2014";
}

export function formatCoord(lat, lng) {
  if (!isNum(lat) || !isNum(lng)) return "\u2014";
  return formatNumber(lat, 5) + ", " + formatNumber(lng, 5);
}

export function formatDateTime(iso) {
  if (!iso) return "\u2014";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "\u2014";
  return d.toLocaleString("id-ID", {
    day: "2-digit", month: "short", year: "numeric",
    hour: "2-digit", minute: "2-digit",
  });
}

export function formatClockWita(date) {
  const d = date instanceof Date ? date : new Date(date || Date.now());
  if (Number.isNaN(d.getTime())) return "--:--:-- WITA";
  try {
    const parts = new Intl.DateTimeFormat("en-GB", {
      timeZone: "Asia/Makassar",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hour12: false,
    }).format(d);
    return parts + " WITA";
  } catch (_) {
    const pad = function (v) { return String(v).padStart(2, "0"); };
    return pad(d.getHours()) + ":" + pad(d.getMinutes()) + ":" + pad(d.getSeconds()) + " WITA";
  }
}

export function formatParamRange(key, low, high) {
  if (!isNum(low) || !isNum(high)) return "";
  const cfg = PARAM[key];
  const dec = cfg ? cfg.dec : 1;
  return formatNumber(low, dec) + "\u2013" + formatNumber(high, dec);
}

export function toInputValue(date) {
  const d = new Date(date);
  if (Number.isNaN(d.getTime())) return "";
  const pad = function (value) { return String(value).padStart(2, "0"); };
  return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate()) +
    "T" + pad(d.getHours()) + ":" + pad(d.getMinutes());
}

export function parseInputDate(value) {
  if (!value) return null;
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? null : d;
}

export function timeAgo(iso, nowMs) {
  if (!iso) return "Belum ada data";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "Belum ada data";
  const ref = isNum(nowMs) ? nowMs : Date.now();
  const minutes = Math.max(0, Math.round((ref - d.getTime()) / 60000));
  if (minutes < 1) return "Baru saja";
  if (minutes < 60) return minutes + " menit lalu";
  if (minutes < 48 * 60) return Math.round(minutes / 60) + " jam lalu";
  return Math.round(minutes / 1440) + " hari lalu";
}

export function formatInterval(secs) {
  if (!isNum(secs) || secs <= 0) return "\u2014";
  if (secs % 604800 === 0) return secs / 604800 + " minggu";
  if (secs % 86400 === 0) return secs / 86400 + " hari";
  if (secs % 3600 === 0) return secs / 3600 + " jam";
  if (secs % 60 === 0) return secs / 60 + " menit";
  return secs + " detik";
}

export function axisLabel(iso, spanHours, compact) {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  const hours = isNum(spanHours) ? spanHours : 24;
  if (hours <= 24) {
    return d.toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
  }
  if (hours <= 7 * 24) {
    if (compact) {
      return d.toLocaleDateString("id-ID", { day: "2-digit", month: "2-digit" }) + " " +
        d.toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
    }
    return d.toLocaleString("id-ID", {
      day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit",
    });
  }
  if (hours <= 90 * 24) {
    return d.toLocaleDateString("id-ID", { day: "2-digit", month: "short" });
  }
  return d.toLocaleDateString("id-ID", { day: "2-digit", month: "short", year: "2-digit" });
}

export function computePresetWindow(presetKey, nowMs) {
  const found = RANGE_PRESETS.find(function (p) { return p.key === presetKey; });
  if (!found || !isNum(found.hours)) return null;
  const end = new Date(nowMs);
  const start = new Date(nowMs - found.hours * 3600000);
  return { from: start, to: end };
}

export function formatPlantLabel(raw) {
  if (!raw) return "\u2014";
  return String(raw)
    .replace(/[-_]+/g, " ")
    .trim()
    .split(/\s+/)
    .map(function (w) { return w ? w.charAt(0).toUpperCase() + w.slice(1) : ""; })
    .join(" ");
}

export function localizeText(text) {
  if (!text) return "";
  return String(text).replace(/(\d+)\.(\d+)/g, "$1,$2");
}

export function localizeAlertMessage(msg) {
  if (!msg) return "";
  return localizeText(String(msg).replace(/waterlogging/gi, "genangan air"));
}

export function localizeExpertText(text) {
  if (!text) return "";
  return String(text)
    .replace(/\bwaterlogging\b/gi, "genangan")
    .replace(/\bdryness\b/gi, "kekeringan")
    .replace(/\bph_shift\b/gi, "pergeseran pH")
    .replace(/\bec_anomaly\b/gi, "anomali EC")
    .replace(/=\s*Low\b/gi, " Rendah")
    .replace(/=\s*Medium\b/gi, " Sedang")
    .replace(/=\s*High\b/gi, " Tinggi")
    .replace(/=\s*Critical\b/gi, " Kritis")
    .replace(/\(Low\)/gi, "(Rendah)")
    .replace(/\(Medium\)/gi, "(Sedang)")
    .replace(/\(High\)/gi, "(Tinggi)")
    .replace(/\(Critical\)/gi, "(Kritis)");
}

export function parseTabFromHash(hash, allowedKeys) {
  const clean = String(hash || "").replace(/^#\/?/, "").split("?")[0].trim();
  if (!clean) return "";
  if (Array.isArray(allowedKeys) && allowedKeys.indexOf(clean) === -1) return "";
  return clean;
}

export function friendlyErrorMessage(status, fallback) {
  if (status === 401) return "Sesi Anda telah berakhir. Silakan masuk kembali.";
  if (status === 403) return "Anda tidak memiliki izin untuk mengakses data ini.";
  if (status === 404) return "Data yang diminta tidak tersedia di server.";
  if (status >= 500) return "Server sedang mengalami gangguan sementara. Silakan coba lagi.";
  return fallback || "Tidak dapat memuat data dari server. Periksa koneksi lalu coba lagi.";
}

export function healthReasonText(row, nowMs) {
  if (!row || !row.status) return "";
  const status = row.status.key;
  const valid = isNum(row.validPct) ? row.validPct : 0;
  if (status === "no_data") return "Belum ada data masuk dalam 24 jam terakhir.";
  if (status === "offline") {
    const ago = row.health && row.health.last_seen ? timeAgo(row.health.last_seen, nowMs) : "lama";
    return "Skor turun karena perangkat offline sejak " + ago + "; " + valid + "% sampel 24 jam terakhir valid.";
  }
  if (status === "stale") {
    return "Pengiriman data tertunda; " + valid + "% sampel 24 jam terakhir valid.";
  }
  if (row.dq && row.dq.cls === "bad") {
    return "Koneksi aktif, namun proporsi data tidak layak pakai tinggi (" + row.unusablePct + "%).";
  }
  if (row.dq && row.dq.cls === "warn") {
    return "Koneksi aktif, tetapi ada " + row.suspectPct + "% sampel mencurigakan yang perlu diperiksa.";
  }
  return "Koneksi stabil dengan " + valid + "% pembacaan valid dalam 24 jam terakhir.";
}

export function shortId(id) {
  return id ? String(id).slice(0, 8) : "\u2014";
}

export function classifyLevel(key, value, reading) {
  if (!isNum(value)) return { level: null, text: "\u2014", cls: "none" };
  if (key === "npk" && reading && reading.npk_category) {
    if (reading.npk_category === "ideal") return { level: 0, text: "Normal", cls: "ok" };
    if (reading.npk_category === "too_little") return { level: 1, text: "Waspada", cls: "warn" };
    return { level: 2, text: "Bahaya", cls: "bad" };
  }
  const cfg = PARAM[key];
  if (!cfg) return { level: null, text: "\u2014", cls: "none" };
  const bad = (cfg.highBad != null && value > cfg.highBad) ||
    (cfg.lowBad != null && value < cfg.lowBad);
  if (bad) return { level: 2, text: "Bahaya", cls: "bad" };
  const warn = (cfg.highWarn != null && value > cfg.highWarn) ||
    (cfg.lowWarn != null && value < cfg.lowWarn);
  if (warn) return { level: 1, text: "Waspada", cls: "warn" };
  return { level: 0, text: "Normal", cls: "ok" };
}

export function thresholdText(key) {
  const cfg = PARAM[key];
  if (!cfg) return "";
  const unit = cfg.unit ? " " + cfg.unit : "";
  const warn = [];
  const bad = [];
  if (cfg.lowWarn != null) warn.push("< " + formatNumber(cfg.lowWarn, cfg.dec) + unit);
  if (cfg.highWarn != null) warn.push("> " + formatNumber(cfg.highWarn, cfg.dec) + unit);
  if (cfg.lowBad != null) bad.push("< " + formatNumber(cfg.lowBad, cfg.dec) + unit);
  if (cfg.highBad != null) bad.push("> " + formatNumber(cfg.highBad, cfg.dec) + unit);
  const parts = [];
  if (warn.length) parts.push("Waspada " + warn.join(" / "));
  if (bad.length) parts.push("Bahaya " + bad.join(" / "));
  return parts.length ? parts.join(" \u00b7 ") : "Tanpa ambang khusus";
}

export function describeTrend(change, key) {
  if (!change || !isNum(change.delta)) return null;
  const cfg = PARAM[key];
  const meta = TREND_TXT[change.direction] || TREND_TXT.stable;
  const unit = cfg && cfg.unit ? " " + cfg.unit : "";
  const dec = cfg ? cfg.dec : 2;
  return {
    cls: meta.cls,
    text: meta.text,
    icon: meta.icon,
    label: meta.text,
    delta: formatSigned(change.delta, dec) + unit,
    percent: isNum(change.percent) ? formatSigned(change.percent, 1) + "%" : "tidak tersedia",
  };
}

export function statusMeta(health) {
  const status = health && health.status && STATUS[health.status] ? health.status : "no_data";
  return { key: status, cls: STATUS[status].cls, text: STATUS[status].text };
}

export function qualityMeta(reading) {
  if (!reading || !reading.quality) return { cls: "none", text: "Belum ada data" };
  const meta = QUALITY_LABEL[reading.quality];
  return meta ? { cls: meta.cls, text: meta.text } : { cls: "info", text: String(reading.quality) };
}

export function alertLevelMeta(level) {
  return ALERT_LEVEL[level] || { cls: "info", text: String(level || "Info") };
}

export function npkMeta(reading) {
  if (!reading || !reading.npk_category) return null;
  return NPK_CAT[reading.npk_category] || null;
}

export function clampPct(value) {
  return Math.min(100, Math.max(0, Math.round(value)));
}

export function healthBand(pct) {
  if (pct >= 70) return "good";
  if (pct >= 40) return "fair";
  return "poor";
}

export function scoreColor(pct) {
  if (pct < 40) return "#dc2626";
  if (pct < 70) return "#d97706";
  return "#16a34a";
}

export function parseKvInputs(inputs) {
  const kv = {};
  (Array.isArray(inputs) ? inputs : []).forEach(function (entry) {
    const idx = String(entry).indexOf("=");
    if (idx > 0) {
      kv[entry.slice(0, idx).trim()] = entry.slice(idx + 1).trim();
    }
  });
  return kv;
}

export function classifyM4Cell(key, val) {
  const cfg = M4_PARAM[key];
  if (!cfg || !isNum(val)) return "";
  if ((cfg.badHigh != null && val >= cfg.badHigh) || (cfg.badLow != null && val <= cfg.badLow)) {
    return "cell-bad";
  }
  if ((cfg.warnHigh != null && val >= cfg.warnHigh) || (cfg.warnLow != null && val <= cfg.warnLow)) {
    return "cell-warn";
  }
  return "";
}

export function m4RiskSeverityClass(score) {
  if (!isNum(score) || score <= 0) return "";
  if (score >= 0.6) return "bad";
  if (score >= 0.3) return "warn";
  return "";
}

export function directionArrowText(dir) {
  if (dir === "rising") return "\u25b2 Naik";
  if (dir === "falling") return "\u25bc Turun";
  return "Stabil";
}

export function formatEChartsAxisTime(ms, spanHours) {
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return "";
  if (spanHours <= 48) {
    return d.toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
  }
  return d.toLocaleDateString("id-ID", { day: "2-digit", month: "short" });
}
