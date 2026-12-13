/*
 * Smart Soil IoT - Entry point dashboard Vue 3 (Imperative Shell).
 * Konstanta, fungsi murni, API, grafik, dan Sistem Pakar dipisahkan di ./js/*.
 */

import {
  ALERT_PRESETS,
  ALERT_RANGE_DAYS,
  DEFAULT_RANGE_HOURS,
  DEV_COLORS,
  EMPTY_HEALTH,
  LIVE_INTERVAL_MS,
  LIVE_KEY,
  M4_PARAM,
  M4_PARAM_ORDER,
  MAX_RANGE_DAYS,
  MAX_RANGE_MS,
  PARAM,
  PARAM_KEYS,
  RANGE_PRESETS,
  SUSPECT_LIMIT,
  TAB_GROUPS,
  TABS,
  THEME_KEY,
  TREND_TXT,
  UNUSABLE_LIMIT,
} from "./js/constants.js";

import {
  alertLevelMeta,
  axisLabel,
  clampPct,
  classifyLevel,
  classifyM4Cell,
  computePresetWindow,
  describeTrend,
  directionArrowText,
  formatArea,
  formatClockWita,
  formatCoord,
  formatDateTime,
  formatInterval,
  formatNumber,
  formatParamRange,
  formatPlantLabel,
  formatSigned,
  formatValue,
  healthBand,
  healthReasonText,
  isNum,
  localizeAlertMessage,
  localizeExpertText,
  localizeText,
  m4RiskSeverityClass,
  npkMeta,
  parseInputDate,
  parseKvInputs,
  parseTabFromHash,
  qualityMeta,
  scoreColor,
  shortId,
  statusMeta,
  thresholdText,
  timeAgo,
  toInputValue,
} from "./js/pure.js";

import {
  fetchJson,
  initPreferences,
  postJson,
  readStoredSession,
  saveStoredSession,
} from "./js/api.js";

import {
  createCompareChart,
  createHistoryChart,
  renderForecastFanChart,
  renderSmallMultipleChart,
  renderSummaryMiniChart,
} from "./js/charts.js";
import { createExpertData, expertComputed, expertMethods } from "./js/expert.js";
import { createPluginsData, pluginsMethods } from "./js/plugins.js";

const prefs = initPreferences();

if (!window.Vue) {
  const appRoot = document.getElementById("app");
  if (appRoot) appRoot.removeAttribute("v-cloak");
  const main = document.querySelector("main") || document.body;
  main.innerHTML =
    '<div class="empty-state"><h2>Vue gagal dimuat</h2><p>Periksa koneksi ke CDN cdnjs lalu muat ulang halaman.</p></div>';
} else {
  const app = window.Vue.createApp({
    data: function () {
      const now = new Date();
      const rangeStart = new Date(now.getTime() - DEFAULT_RANGE_HOURS * 3600000);
      const alertStart = new Date(now.getTime() - ALERT_RANGE_DAYS * 24 * 3600 * 1000);
      const saved = readStoredSession();
      return Object.assign(
        {
          authToken: saved.token,
          authUser: saved.user,
          authMode: "login",
          demoAvailable: false,
          loginNotice: "",
          loginSuccess: "",
          loginUsername: "",
          loginPassword: "",
          registerForm: { username: "", email: "", password: "", role: "Operator" },
          forgotForm: { username: "", email: "", new_password: "" },
          loginBusy: false,
          loginError: "",
          m2State: { network_online: true, devices: [], offline_buffer: [], users: [] },
          m2Busy: false,
          m2Msg: "",
          m2MsgType: "ok",
          confirmDialog: null,
          intervalDrafts: {},
          ownerDrafts: {},
          roleDrafts: {},
          regForm: {
            device_id: "esp32-gambut-02",
            nama: "Alat Sensor Blok B",
            tipe: "ESP32 + Wi-Fi HTTP",
            initial_interval_sec: 15,
            owner_username: "petani_siti",
            plot_id: "",
            plot_name: "Lahan Gambut Blok B",
            plant: "padi",
            area_ha: 1.4,
          },
          newUserForm: { username: "", email: "", password: "", role: "Operator" },
          devices: [],
          overview: null,
          alerts: [],
          latestByDevice: {},
          healthByDevice: {},
          selectedDeviceId: "",
          selectedParam: "moisture",
          rangePreset: "24h",
          customRangeOpen: false,
          fromInput: toInputValue(rangeStart),
          toInput: toInputValue(now),
          maxDateTime: toInputValue(now),
          rangeFrom: rangeStart.toISOString(),
          rangeTo: now.toISOString(),
          tab: "ringkasan",
          sidebarOpen: false,
          sidebarCollapsed: (function () {
            try { return localStorage.getItem("soil_sidebar_collapsed") === "1"; } catch (_) { return false; }
          })(),
          detailSeries: null,
          compareParam: "moisture",
          compareSeries: {},
          analysisData: null,
          forecastData: null,
          prescriptionData: null,
          analysisSeries: null,
          analysisMultiSeries: {},
          analysisChartParam: "moisture",
          analysisChartMode: "combined",
          analysisViewMode: "focus",
          summaryChartParam: "moisture",
          summarySeries: null,
          selectedHorizon: "all",
          analysisError: "",
          analysisErrorDetail: "",
          forecastError: "",
          prescriptionError: "",
          analysisLoading: false,
          m4ParamOrder: M4_PARAM_ORDER,
          m4Param: M4_PARAM,
          anomalyParamFilter: "all",
          anomalySeverityFilter: "all",
          showAllAnomalies: false,
          alertPreset: "1y",
          alertPresets: ALERT_PRESETS,
          alertLevelFilter: "all",
          alertDeviceFilter: "all",
          alertFromInput: toInputValue(alertStart),
          alertToInput: toInputValue(now),
          pending: 0,
          allPending: 0,
          loaded: false,
          statusFilter: "all",
          problemOnly: false,
          error: "",
          errorDetail: "",
          updatedAt: "",
          liveClock: formatClockWita(now),
          liveEnabled: prefs.live,
          theme: prefs.theme,
          param: PARAM,
          metricKeys: PARAM_KEYS,
          tabs: TABS,
          rangePresets: RANGE_PRESETS,
          SUSPECT_LIMIT: SUSPECT_LIMIT,
          UNUSABLE_LIMIT: UNUSABLE_LIMIT,
        },
        createExpertData(),
        createPluginsData()
      );
    },

    computed: Object.assign(
      {
        isLoading: function () {
          return this.pending > 0;
        },
        rangeInfo: function () {
          const from = new Date(this.rangeFrom);
          const to = new Date(this.rangeTo);
          const hours = Math.max(1, (to.getTime() - from.getTime()) / 3600000);
          return {
            from: from,
            to: to,
            hours: hours,
            label: formatDateTime(this.rangeFrom) + " \u2014 " + formatDateTime(this.rangeTo),
          };
        },
        rangeError: function () {
          const from = parseInputDate(this.fromInput);
          const to = parseInputDate(this.toInput);
          const max = parseInputDate(this.maxDateTime) || new Date();
          if (!from || !to) return "Isi tanggal dan jam mulai serta akhir.";
          if (from.getTime() > max.getTime()) return "Waktu mulai tidak boleh melewati waktu sekarang.";
          if (to.getTime() > max.getTime()) return "Waktu akhir tidak boleh melewati waktu sekarang.";
          if (from.getTime() >= to.getTime()) return "Waktu mulai harus lebih awal dari waktu akhir.";
          if (to.getTime() - from.getTime() > MAX_RANGE_MS) return "Rentang maksimal 1 tahun (366 hari).";
          return "";
        },
        alertRangeError: function () {
          const from = parseInputDate(this.alertFromInput);
          const to = parseInputDate(this.alertToInput);
          const max = parseInputDate(this.maxDateTime) || new Date();
          if (from && from.getTime() > max.getTime()) {
            return "Waktu awal peringatan tidak boleh melewati waktu sekarang.";
          }
          if (to && to.getTime() > max.getTime()) {
            return "Waktu akhir peringatan tidak boleh melewati waktu sekarang.";
          }
          if (from && to && from.getTime() >= to.getTime()) {
            return "Waktu awal peringatan harus lebih awal dari waktu akhir.";
          }
          if (from && to && to.getTime() - from.getTime() > MAX_RANGE_MS) {
            return "Rentang peringatan maksimal 1 tahun (366 hari).";
          }
          return "";
        },
        alertRangeLabel: function () {
          const from = parseInputDate(this.alertFromInput);
          const to = parseInputDate(this.alertToInput);
          if (!from || !to) return "Semua waktu";
          return formatDateTime(from.toISOString()) + " \u2014 " + formatDateTime(to.toISOString());
        },
        showGlobalRange: function () {
          return this.tab === "detail" || this.tab === "banding" || this.tab === "analisis";
        },
        viewState: function () {
          if (this.devices.length) return "ready";
          if (this.allPending > 0 || !this.loaded) return "loading";
          if (this.error) return "error";
          return "empty";
        },
        visibleTabs: function () {
          const role = this.authUser ? this.authUser.role : "";
          return this.tabs.filter(function (t) {
            return !t.roles || t.roles.indexOf(role) !== -1;
          });
        },
        groupedTabs: function () {
          const visible = this.visibleTabs;
          return TAB_GROUPS
            .map(function (group) {
              return {
                key: group.key,
                label: group.label,
                items: visible.filter(function (item) { return item.group === group.key; }),
              };
            })
            .filter(function (group) { return group.items.length > 0; });
        },
        activeTabLabel: function () {
          const key = this.tab;
          const found = this.visibleTabs.find(function (item) { return item.key === key; });
          return found ? found.label : "Ringkasan";
        },
        isDark: function () {
          return this.theme === "dark";
        },
        plotsById: function () {
          const map = {};
          const plots = this.overview && Array.isArray(this.overview.plots) ? this.overview.plots : [];
          plots.forEach(function (item) {
            if (item && item.plot && item.plot.plot_id) map[item.plot.plot_id] = item.plot;
          });
          return map;
        },
        conditionRows: function () {
          const self = this;
          return this.devices.map(function (device) {
            const latest = self.latestByDevice[device.device_id] || null;
            return {
              device: device,
              latest: latest,
              health: self.healthFor(device),
              status: statusMeta(self.healthFor(device)),
              quality: qualityMeta(latest),
              npk: npkMeta(latest),
              plot: device.plot_id ? self.plotsById[device.plot_id] || null : null,
              metrics: self.metricKeys.map(function (key) {
                const value = latest ? latest[PARAM[key].field] : null;
                return { key: key, value: value, level: classifyLevel(key, value, latest) };
              }),
            };
          });
        },
        selectedRow: function () {
          const id = this.selectedDeviceId;
          return this.conditionRows.find(function (row) { return row.device.device_id === id; }) ||
            this.conditionRows[0] || null;
        },
        selectedLatest: function () {
          return this.selectedRow ? this.selectedRow.latest : null;
        },
        selectedQuality: function () {
          return qualityMeta(this.selectedLatest);
        },
        selectedNpk: function () {
          return npkMeta(this.selectedLatest);
        },
        selectedPlot: function () {
          const device = this.selectedRow ? this.selectedRow.device : null;
          return device && device.plot_id ? this.plotsById[device.plot_id] || null : null;
        },
        selectedTrend: function () {
          return this.detailSeries ? describeTrend(this.detailSeries.change, this.selectedParam) : null;
        },
        historyHasData: function () {
          const buckets = this.detailSeries && this.detailSeries.buckets ? this.detailSeries.buckets : [];
          return buckets.some(function (bucket) { return isNum(bucket.mean); });
        },
        intervalText: function () {
          return this.detailSeries ? formatInterval(this.detailSeries.interval_secs) : "\u2014";
        },
        detailDataCoverageNote: function () {
          const buckets = this.detailSeries && Array.isArray(this.detailSeries.buckets)
            ? this.detailSeries.buckets : [];
          if (!buckets.length || !this.rangeFrom) return "";
          const firstMs = Date.parse(buckets[0].start);
          const fromMs = Date.parse(this.rangeFrom);
          if (!Number.isFinite(firstMs) || !Number.isFinite(fromMs)) return "";
          if (firstMs - fromMs > 24 * 3600 * 1000) {
            return "Data tersimpan baru tersedia mulai " + formatDateTime(buckets[0].start) +
              " (belum ada rekaman sensor sebelum tanggal ini).";
          }
          return "";
        },
        compareDataCoverageNote: function () {
          const series = this.compareSeries || {};
          let earliest = Infinity;
          let earliestIso = "";
          Object.keys(series).forEach(function (deviceId) {
            const buckets = series[deviceId] && series[deviceId].buckets;
            if (Array.isArray(buckets) && buckets.length) {
              const ms = Date.parse(buckets[0].start);
              if (Number.isFinite(ms) && ms < earliest) {
                earliest = ms;
                earliestIso = buckets[0].start;
              }
            }
          });
          const fromMs = Date.parse(this.rangeFrom);
          if (!earliestIso || !Number.isFinite(fromMs)) return "";
          if (earliest - fromMs > 24 * 3600 * 1000) {
            return "Data tersimpan baru tersedia mulai " + formatDateTime(earliestIso) +
              " (belum ada rekaman sensor sebelum tanggal ini).";
          }
          return "";
        },
        compareHasData: function () {
          const series = this.compareSeries;
          return Object.keys(series).some(function (deviceId) {
            const buckets = series[deviceId] && series[deviceId].buckets;
            return Array.isArray(buckets) && buckets.some(function (bucket) { return isNum(bucket.mean); });
          });
        },
        filteredAlerts: function () {
          const self = this;
          const from = parseInputDate(this.alertFromInput);
          const to = parseInputDate(this.alertToInput);
          const fromMs = from ? from.getTime() : -Infinity;
          const toMs = this.alertPreset === "custom" && to ? to.getTime() + 59999 : Infinity;
          const selected = this.alertDeviceFilter === "all" ? null :
            this.devices.find(function (d) { return d.device_id === self.alertDeviceFilter; }) || null;
          const rows = this.alerts.filter(function (alert) {
            if (self.alertLevelFilter !== "all" && alert.level !== self.alertLevelFilter) return false;
            if (selected) {
              if (!selected.plot_id || selected.plot_id !== alert.plot_id) return false;
            }
            const ts = Date.parse(alert.ts);
            return !Number.isFinite(ts) || (ts >= fromMs && ts <= toMs);
          });
          return rows.slice().sort(function (a, b) { return Date.parse(b.ts) - Date.parse(a.ts); });
        },
        activeAlertCounts: function () {
          let critical = 0;
          let warning = 0;
          (this.alerts || []).forEach(function (a) {
            if (a.level === "critical") critical += 1;
            else if (a.level === "warning") warning += 1;
          });
          return { critical: critical, warning: warning, total: critical + warning };
        },
        fleetSummary: function () {
          const total = this.statusRows.length;
          const online = this.statusCounts.online || 0;
          const offline = this.statusCounts.offline || 0;
          const stale = this.statusCounts.stale || 0;
          const alerts = this.activeAlertCounts;
          return {
            total: total,
            online: online,
            offline: offline,
            stale: stale,
            critical: alerts.critical,
            warning: alerts.warning,
          };
        },
        statusRows: function () {
          const self = this;
          return this.devices.map(function (device) {
            const health = self.healthFor(device);
            const latest = self.latestFor(device);
            const pct = clampPct((health.score || 0) * 100);
            const suspectPct = clampPct((health.suspect_ratio || 0) * 100);
            const unusablePct = Math.min(clampPct((health.unusable_ratio || 0) * 100), 100 - suspectPct);
            const status = statusMeta(health);
            let dq = { cls: "ok", text: "Data bersih" };
            if (health.status === "no_data") dq = { cls: "none", text: "Belum ada data" };
            else if (unusablePct >= UNUSABLE_LIMIT) dq = { cls: "bad", text: "Tidak layak pakai \u2014 perlu kalibrasi" };
            else if (suspectPct >= SUSPECT_LIMIT) dq = { cls: "warn", text: "Mencurigakan \u2014 perlu dicek" };
            const problem = status.key === "offline" || status.key === "stale" ||
              dq.cls === "bad" || dq.cls === "warn" || (status.key !== "no_data" && pct < 40);
            return {
              device: device,
              health: health,
              status: status,
              scorePct: pct,
              scoreColor: scoreColor(pct),
              suspectPct: suspectPct,
              unusablePct: unusablePct,
              validPct: health.status === "no_data" ? 0 : Math.max(0, 100 - suspectPct - unusablePct),
              dq: dq,
              problem: problem,
              quality: qualityMeta(latest),
            };
          });
        },
        statusCounts: function () {
          const counts = { online: 0, stale: 0, offline: 0, no_data: 0 };
          this.statusRows.forEach(function (row) {
            if (counts[row.status.key] != null) counts[row.status.key] += 1;
          });
          return counts;
        },
        avgHealth: function () {
          if (!this.statusRows.length) return 0;
          const total = this.statusRows.reduce(function (sum, row) { return sum + row.scorePct; }, 0);
          return Math.round(total / this.statusRows.length);
        },
        avgHealthColor: function () {
          return scoreColor(this.avgHealth);
        },
        healthVerdict: function () {
          const band = healthBand(this.avgHealth);
          if (band === "good") return { cls: "ok", text: "Sehat" };
          if (band === "fair") return { cls: "warn", text: "Perlu perhatian" };
          return { cls: "bad", text: "Kritis" };
        },
        statusSummary: function () {
          const rows = this.statusRows;
          const bands = { good: 0, fair: 0, poor: 0 };
          let suspectDevices = 0;
          let unusableDevices = 0;
          let problemCount = 0;
          let suspectSum = 0;
          let unusableSum = 0;
          rows.forEach(function (row) {
            bands[healthBand(row.scorePct)] += 1;
            if (row.suspectPct >= SUSPECT_LIMIT) suspectDevices += 1;
            if (row.unusablePct >= UNUSABLE_LIMIT) unusableDevices += 1;
            if (row.problem) problemCount += 1;
            suspectSum += row.suspectPct;
            unusableSum += row.unusablePct;
          });
          const n = rows.length || 1;
          return {
            bands: bands,
            suspectDevices: suspectDevices,
            unusableDevices: unusableDevices,
            problemCount: problemCount,
            avgSuspect: Math.round(suspectSum / n),
            avgUnusable: Math.round(unusableSum / n),
          };
        },
        statusFilters: function () {
          const c = this.statusCounts;
          return [
            { key: "all", label: "Semua", count: this.statusRows.length },
            { key: "online", label: "Online", count: c.online },
            { key: "stale", label: "Tertunda", count: c.stale },
            { key: "offline", label: "Offline", count: c.offline },
            { key: "no_data", label: "Belum ada data", count: c.no_data },
          ];
        },
        filteredStatusRows: function () {
          const filter = this.statusFilter;
          const problemOnly = this.problemOnly;
          return this.statusRows.filter(function (row) {
            if (filter !== "all" && row.status.key !== filter) return false;
            return !problemOnly || row.problem;
          });
        },
        prescriptionHasAction: function () {
          return Boolean(
            this.prescriptionData &&
            (this.prescriptionData.irrigation || this.prescriptionData.amendment)
          );
        },
        analysisSummary: function () {
          const data = this.analysisData;
          const risks = data && Array.isArray(data.risks) ? data.risks : [];
          const peak = risks.reduce(function (best, item) {
            return !best || item.score > best.score ? item : best;
          }, null);
          const peakPct = peak ? this.pct(peak.score) : 0;
          const peakMeta = peak ? this.riskLevelMeta(peak.level) : this.riskLevelMeta("low");
          let peakLabel = "Semua indikator risiko ekstrem dalam batas aman.";
          if (peak && peakPct > 0) {
            peakLabel = "Risiko utama: " + this.riskLabel(peak.kind);
          } else if (this.prescriptionHasAction) {
            peakLabel = "Risiko ekstrem rendah, namun penyesuaian budidaya disarankan di bawah.";
          }
          const anomalyCount = data && Array.isArray(data.anomalies) ? data.anomalies.length : 0;
          const confidencePct = peak ? this.pct(peak.confidence) : 0;
          return {
            peakPct: peakPct,
            peakMeta: peakMeta,
            peakLabel: peakLabel,
            anomalyCount: anomalyCount,
            confidencePct: confidencePct,
          };
        },
        analysisExtras: function () {
          const inputs = this.analysisData && this.analysisData.provenance &&
            Array.isArray(this.analysisData.provenance.inputs)
            ? this.analysisData.provenance.inputs : [];
          const kv = {};
          inputs.forEach(function (entry) {
            const idx = String(entry).indexOf("=");
            if (idx > 0) {
              kv[entry.slice(0, idx).trim()] = entry.slice(idx + 1).trim();
            }
          });

          let sqi = null;
          if (kv.sqi_score != null) {
            const num = parseFloat(kv.sqi_score);
            if (Number.isFinite(num)) {
              sqi = {
                score: num,
                scorePct: clampPct(num),
                scoreText: formatNumber(num, 0),
                category: kv.sqi_category || "",
                meta: this.sqiMeta(kv.sqi_category),
              };
            }
          }

          let forecast12h = null;
          const m12 = kv.forecast_12h_moisture_pct != null ? parseFloat(kv.forecast_12h_moisture_pct) : NaN;
          const c12 = kv.forecast_12h_confidence != null ? parseFloat(kv.forecast_12h_confidence) : NaN;
          let sqi12 = null;
          if (kv.forecast_12h_sqi) {
            const match = /^([0-9.]+)\s*(?:\(([^)]+)\))?/.exec(kv.forecast_12h_sqi);
            if (match) {
              const val = parseFloat(match[1]);
              const cat = match[2] || "";
              if (Number.isFinite(val)) {
                sqi12 = { scoreText: formatNumber(val, 0), meta: this.sqiMeta(cat) };
              }
            }
          }
          if (Number.isFinite(m12) || sqi12) {
            forecast12h = {
              moisturePct: Number.isFinite(m12) ? m12 : null,
              sqi: sqi12,
              confidencePct: Number.isFinite(c12) ? this.pct(c12) : null,
            };
          }

          return { sqi: sqi, forecast12h: forecast12h };
        },
        activeForecastHorizon: function () {
          const list = this.forecastData && Array.isArray(this.forecastData.horizons)
            ? this.forecastData.horizons : [];
          if (this.selectedHorizon === "all") return null;
          return list.find((h) => h.horizon_hours === this.selectedHorizon) || list[0] || null;
        },
        forecastSqi24h: function () {
          const list = this.forecastData && Array.isArray(this.forecastData.horizons)
            ? this.forecastData.horizons : [];
          if (!list.length) return null;
          const h24 = list.find((h) => h.horizon_hours === 24) || list[list.length - 1];
          if (!h24 || !h24.predicted_sqi || !isNum(h24.predicted_sqi.score)) return null;
          const scorePct = clampPct(h24.predicted_sqi.score);
          return {
            horizonHours: h24.horizon_hours,
            scorePct: scorePct,
            scoreText: formatNumber(h24.predicted_sqi.score, 0),
            meta: this.sqiMeta(h24.predicted_sqi.category),
          };
        },
        trendRows: function () {
          const data = this.analysisData;
          const trends = data && Array.isArray(data.trends) ? data.trends : [];
          const latest = this.selectedLatest;
          return trends.map((t) => {
            const cfg = PARAM[t.parameter];
            const current = latest && cfg ? latest[cfg.field] : null;
            return {
              parameter: t.parameter,
              current: current,
              slope: t.slope_per_hour,
              confidence: t.confidence,
              dir: this.trendDirectionMeta(t.direction),
            };
          });
        },
        filteredAnomalies: function () {
          const list = this.analysisData && Array.isArray(this.analysisData.anomalies)
            ? this.analysisData.anomalies : [];
          const pFilter = this.anomalyParamFilter;
          const sFilter = this.anomalySeverityFilter;
          return list
            .filter(function (an) {
              if (pFilter !== "all" && an.parameter !== pFilter) return false;
              if (sFilter !== "all" && an.severity !== sFilter) return false;
              return true;
            })
            .slice()
            .sort(function (a, b) {
              return Date.parse(b.ts) - Date.parse(a.ts);
            });
        },
        displayedAnomalies: function () {
          return this.showAllAnomalies
            ? this.filteredAnomalies
            : this.filteredAnomalies.slice(0, 5);
        },
        m4ExecKpi: function () {
          const a = this.analysisData;
          if (!a) return null;
          const rx = this.prescriptionData;
          const kv = parseKvInputs(a.provenance && a.provenance.inputs);
          const sqiRaw = kv.sqi_score != null ? parseFloat(kv.sqi_score) : NaN;
          const sqiMeta = this.sqiMeta(kv.sqi_category);

          const risks = Array.isArray(a.risks) ? a.risks : [];
          const peak = risks.reduce(function (best, cur) {
            return !best || cur.score > best.score ? cur : best;
          }, null);
          const peakPctVal = peak ? this.pct(peak.score) : 0;
          const peakMeta = peak ? this.riskLevelMeta(peak.level) : this.riskLevelMeta("low");
          const horizons = this.forecastData && Array.isArray(this.forecastData.horizons)
            ? this.forecastData.horizons : [];
          const h24 = horizons.length ? horizons[horizons.length - 1] : null;
          const dom24 = h24 && h24.dominant_risk;
          let riskNote = "Semua 4 indikator risiko dalam batas aman";
          if (peakPctVal === 0 && dom24 && dom24.score >= 0.3) {
            riskNote = "Saat ini aman; proyeksi +" + h24.horizon_hours + "j: " +
              this.riskLabel(dom24.kind) + " " + this.pct(dom24.score) + "%";
          } else if (peakPctVal > 0 && peak) {
            riskNote = "Dominan saat ini: " + this.riskLabel(peak.kind);
          }

          let dssVal = "Optimal";
          let dssBadge = { cls: "ok", text: "Sesuai target" };
          let dssNote = "Tidak ada tindakan mendesak";
          if (this.prescriptionError) {
            dssVal = "Gagal dimuat";
            dssBadge = { cls: "bad", text: "Error" };
            dssNote = "Gagal mengambil rekomendasi tindakan";
          } else if (!rx) {
            dssVal = "\u2014";
            dssBadge = { cls: "none", text: "Belum tersedia" };
            dssNote = "Data preskripsi belum tersedia pada rentang ini";
          } else if (rx.irrigation) {
            dssVal = formatNumber(rx.irrigation.water_volume_liters_per_m2, 1) + " L/m\u00b2";
            dssBadge = { cls: "warn", text: "Perlu irigasi" };
            dssNote = "Durasi siram " + formatNumber(rx.irrigation.recommended_duration_minutes, 0) +
              " menit \u00b7 pH " + (rx.amendment ? "perlu penyesuaian" : "optimal");
          } else if (rx.amendment) {
            dssVal = formatNumber(rx.amendment.grams_per_m2, 0) + " g/m\u00b2";
            dssBadge = { cls: "warn", text: "Ameliorasi pH" };
            dssNote = rx.amendment.action_label + " \u00b7 Irigasi cukup";
          } else {
            dssNote = "Kelembapan " + formatValue("moisture", rx.current_moisture_pct) + " \u00b7 pH " + formatValue("ph", rx.mean_ph);
          }

          const confVal = peak ? peak.confidence : (rx ? rx.confidence : 0);
          const confPct = this.pct(confVal);
          const agg = kv.aggregation ? kv.aggregation.toUpperCase() : "SMA-3";
          const anomalyCount = Array.isArray(a.anomalies) ? a.anomalies.length : 0;

          return {
            sqiVal: isNum(sqiRaw) ? formatNumber(sqiRaw, 0) : "\u2014",
            sqiBadge: isNum(sqiRaw) ? sqiMeta : { cls: "none", text: "\u2014" },
            peakPct: peakPctVal,
            peakBadge: peakMeta,
            riskNote: riskNote,
            dssVal: dssVal,
            dssBadge: dssBadge,
            dssNote: dssNote,
            confPct: confPct,
            sampleCount: a.sample_count,
            confNote: agg + " \u00b7 " + anomalyCount + " anomali terdeteksi",
          };
        },
        m4ParamStrip: function () {
          const a = this.analysisData;
          if (!a) return [];
          const trendsByParam = {};
          (a.trends || []).forEach(function (t) { trendsByParam[t.parameter] = t; });
          const kv = parseKvInputs(a.provenance && a.provenance.inputs);
          const meanKeyMap = {
            moisture: "mean_moisture_pct",
            ph: "mean_ph",
            ec: "mean_ec_ms_cm",
            temperature: "mean_temperature_c",
            npk: "mean_npk_pct",
          };
          const horizons = this.forecastData && Array.isArray(this.forecastData.horizons)
            ? this.forecastData.horizons : [];
          const h0 = horizons.length && Array.isArray(horizons[0].parameters) ? horizons[0].parameters : [];
          const baseByParam = {};
          h0.forEach(function (p) { baseByParam[p.parameter] = p.baseline_value; });
          const latest = this.selectedLatest;

          const gaugeCfg = {
            moisture: { min: 0, optLo: 45, optHi: 75, max: 100, label: "Optimal 45\u201375%" },
            ph: { min: 2, optLo: 3.5, optHi: 5.5, max: 10, label: "Optimal 3,5\u20135,5" },
            ec: { min: 0, optLo: 0, optHi: 1.0, max: 3.0, label: "Optimal \u2264 1,0 mS/cm" },
            temperature: { min: 10, optLo: 20, optHi: 32, max: 45, label: "Optimal 20\u201332 \u00b0C" },
            npk: { min: 0, optLo: 33.3, optHi: 66.6, max: 100, label: "Optimal 33\u201367%" },
          };

          return M4_PARAM_ORDER.map((key) => {
            const cfg = M4_PARAM[key];
            const g = gaugeCfg[key];
            const t = trendsByParam[key];
            let val = isNum(baseByParam[key]) ? baseByParam[key] : NaN;
            if (!isNum(val) && kv[meanKeyMap[key]] != null) {
              val = parseFloat(kv[meanKeyMap[key]]);
            }
            if (!isNum(val) && latest && cfg && isNum(latest[cfg.field])) {
              val = latest[cfg.field];
            }
            const cellCls = classifyM4Cell(key, val);
            const dotCls = cellCls === "cell-bad" ? "bad" : (cellCls === "cell-warn" ? "warn" : "");
            const span = Math.max(0.001, g.max - g.min);
            const optLeftPct = Math.max(0, Math.min(100, ((g.optLo - g.min) / span) * 100));
            const optWidthPct = Math.max(4, Math.min(100 - optLeftPct, ((g.optHi - g.optLo) / span) * 100));
            const hasMarker = isNum(val);
            const markerPct = hasMarker ? Math.max(0, Math.min(100, ((val - g.min) / span) * 100)) : 0;
            return {
              key: key,
              label: cfg.label,
              valText: hasMarker ? formatValue(key, val) : "\u2014",
              cellCls: cellCls,
              dotCls: dotCls,
              dirText: t ? directionArrowText(t.direction) : "Stabil",
              slopeText: t ? formatSigned(t.slope_per_hour, 3) + " " + cfg.slopeUnit : "\u2014",
              optLeftPct: optLeftPct,
              optWidthPct: optWidthPct,
              markerPct: markerPct,
              hasMarker: hasMarker,
              zoneLabel: g.label,
            };
          });
        },
        m4SensorFreshness: function () {
          const h = this.selectedDeviceId ? this.healthByDevice[this.selectedDeviceId] : null;
          if (!h) {
            return { cls: "none", dotCls: "", label: "Status belum tersedia" };
          }
          const st = h.status;
          const ago = h.last_seen ? timeAgo(h.last_seen) : "";
          if (st === "online") {
            return { cls: "ok", dotCls: "ok", label: ago ? "Online \u00b7 diperbarui " + ago : "Online" };
          }
          if (st === "stale") {
            return { cls: "warn", dotCls: "warn", label: ago ? "Data lama \u00b7 " + ago : "Data lama" };
          }
          if (st === "offline") {
            return { cls: "bad", dotCls: "bad", label: ago ? "Offline \u00b7 " + ago : "Offline" };
          }
          return { cls: "none", dotCls: "", label: "Belum ada data" };
        },
        m4AlertBanner: function () {
          const a = this.analysisData;
          if (!a) return null;
          const active = (this.alerts || []).filter(function (al) {
            return al.level === "critical" || al.level === "warning";
          });
          if (!active.length) return null;
          const local = active.filter(function (al) { return al.plot_id === a.plot_id; });
          const useList = local.length ? local : active;
          const crit = useList.filter(function (al) { return al.level === "critical"; }).length;
          const warn = useList.filter(function (al) { return al.level === "warning"; }).length;
          return {
            isCrossPlot: !local.length,
            critical: crit,
            warning: warn,
            isCritical: local.length ? crit > 0 : false,
            message: localizeAlertMessage(useList[0].message),
          };
        },
        m4ConclusionBanner: function () {
          const a = this.analysisData;
          const kpi = this.m4ExecKpi;
          if (!a || !kpi) return null;
          const plot = this.plotNameFor(a.plot_id);
          const rx = this.prescriptionData;
          const risks = Array.isArray(a.risks) ? a.risks : [];
          const peak = risks.reduce(function (best, cur) {
            return !best || cur.score > best.score ? cur : best;
          }, null);
          const etas = this.forecastData && Array.isArray(this.forecastData.threshold_etas)
            ? this.forecastData.threshold_etas : [];
          const soonEta = etas.length ? etas[0] : null;

          const actions = [];
          if (rx && rx.irrigation) actions.push("irigasi " + formatNumber(rx.irrigation.water_volume_liters_per_m2, 1) + " L/m\u00b2");
          if (rx && rx.amendment) actions.push(rx.amendment.action_label.toLowerCase() + " " + formatNumber(rx.amendment.grams_per_m2, 0) + " g/m\u00b2");

          let cls = "ok";
          let statusPhrase = "dalam kondisi baik";
          if (kpi.sqiBadge.cls === "bad" || (peak && (peak.level === "critical" || peak.level === "high"))) {
            cls = "bad";
            statusPhrase = "dalam kondisi kritis";
          } else if (kpi.sqiBadge.cls === "warn" || (peak && peak.level === "medium") || actions.length) {
            cls = "warn";
            statusPhrase = "memerlukan perhatian";
          } else if (kpi.sqiBadge.text === "Sangat Baik") {
            statusPhrase = "dalam kondisi sangat baik";
          }

          let text = plot + " " + statusPhrase + " (SQI " + kpi.sqiVal + ")";
          if (peak && this.pct(peak.score) > 0) {
            text += " dengan risiko dominan " + this.riskLabel(peak.kind).toLowerCase() + " " + this.pct(peak.score) + "%";
          }
          if (soonEta) {
            text += " (ETA " + this.riskLabel(soonEta.kind).toLowerCase() + " ~" + formatNumber(soonEta.estimated_hours, 1) + " jam)";
          }
          if (actions.length) {
            text += " \u2014 disarankan segera lakukan " + actions.join(" & ") + ".";
          } else if (this.prescriptionError) {
            text += " \u2014 rekomendasi tindakan belum dapat dimuat.";
          } else {
            text += " \u2014 pertahankan kondisi lahan saat ini.";
          }
          return { cls: cls, text: text };
        },
        m4ExpertReco: function () {
          const a = this.analysisData;
          const plotId = a ? a.plot_id : (this.selectedDevice ? this.selectedDevice.plot_id : null);
          if (!plotId || !Array.isArray(this.expertRecommendations)) return null;
          return this.expertRecommendations.find(function (item) {
            return item.plot_id === plotId;
          }) || null;
        },
        selectedPlantName: function () {
          const fromDev = this.plantName(this.selectedDevice);
          if (fromDev && fromDev !== "\u2014") return fromDev;
          if (this.m4ExpertReco && this.m4ExpertReco.plant_name) {
            return formatPlantLabel(this.m4ExpertReco.plant_name);
          }
          return "\u2014";
        },
        summaryMoistureGauge: function () {
          const latest = this.selectedLatest;
          const val = latest && isNum(latest.moisture_pct) ? latest.moisture_pct : NaN;
          const hasVal = isNum(val);
          const pctPos = hasVal ? Math.max(0, Math.min(100, val)) : 0;
          let zoneText = "Belum ada data";
          let zoneCls = "none";
          if (hasVal) {
            if (val < 40) { zoneText = "Kering Kritis"; zoneCls = "bad"; }
            else if (val < 45) { zoneText = "Agak Kering"; zoneCls = "warn"; }
            else if (val <= 75) { zoneText = "Zona Optimal"; zoneCls = "ok"; }
            else if (val <= 85) { zoneText = "Agak Jenuh"; zoneCls = "warn"; }
            else { zoneText = "Jenuh / Genangan"; zoneCls = "bad"; }
          }
          return {
            hasVal: hasVal,
            valText: hasVal ? formatValue("moisture", val) : "\u2014",
            pctPos: pctPos,
            zoneText: zoneText,
            zoneCls: zoneCls,
          };
        },
        summaryRecentEvents: function () {
          const plotId = this.selectedDevice ? this.selectedDevice.plot_id : null;
          const items = [];
          (this.alerts || []).forEach((al) => {
            if (plotId && al.plot_id !== plotId) return;
            const meta = alertLevelMeta(al.level);
            items.push({
              ts: al.ts,
              kind: "Peringatan",
              cls: meta.cls,
              badge: meta.text,
              message: localizeAlertMessage(al.message),
            });
          });
          const anoms = this.analysisData && Array.isArray(this.analysisData.anomalies)
            ? this.analysisData.anomalies : [];
          anoms.forEach((an) => {
            const meta = this.riskLevelMeta(an.severity);
            items.push({
              ts: an.ts,
              kind: "Anomali " + this.paramLabel(an.parameter),
              cls: meta.cls,
              badge: meta.text,
              message: an.description,
            });
          });
          return items
            .sort((a, b) => Date.parse(b.ts) - Date.parse(a.ts))
            .slice(0, 4);
        },
        analysisSparseNote: function () {
          const buckets = this.analysisSeries && Array.isArray(this.analysisSeries.buckets)
            ? this.analysisSeries.buckets.filter((b) => isNum(b.mean)) : [];
          if (buckets.length === 1) {
            return "Baru tersedia 1 titik agregasi \u2014 garis riwayat akan terbentuk setelah data terkumpul di \u22652 interval waktu.";
          }
          return "";
        },
        detailSparseNote: function () {
          const buckets = this.detailSeries && Array.isArray(this.detailSeries.buckets)
            ? this.detailSeries.buckets.filter((b) => isNum(b.mean)) : [];
          if (buckets.length === 1) {
            return "Baru tersedia 1 titik agregasi \u2014 garis riwayat akan terbentuk setelah data terkumpul di \u22652 interval waktu.";
          }
          return "";
        },
        summarySparseNote: function () {
          const buckets = this.summarySeries && Array.isArray(this.summarySeries.buckets)
            ? this.summarySeries.buckets.filter((b) => isNum(b.mean)) : [];
          if (buckets.length === 1) {
            return "Baru tersedia 1 titik agregasi \u2014 garis riwayat akan terbentuk setelah data terkumpul di \u22652 interval waktu.";
          }
          return "";
        },
        summaryMiniHasData: function () {
          const buckets = this.summarySeries && Array.isArray(this.summarySeries.buckets)
            ? this.summarySeries.buckets : [];
          return buckets.some((b) => isNum(b.mean));
        },
        m4MatrixRows: function () {
          const rep = this.forecastData;
          const horizons = rep && Array.isArray(rep.horizons) ? rep.horizons : [];
          if (!horizons.length) return [];
          return M4_PARAM_ORDER.map((key) => {
            const cfg = M4_PARAM[key];
            const hCells = horizons.map((h) => (h.parameters || []).find((p) => p.parameter === key) || null);
            const first = hCells.find(Boolean);
            return {
              key: key,
              label: cfg.label,
              unit: cfg.unit,
              baselineText: first ? formatNumber(first.baseline_value, cfg.dec) : "\u2014",
              slopeText: first ? formatSigned(first.slope_per_hour, 3) : "\u2014",
              cells: hCells.map((p) => {
                if (!p) return { empty: true };
                return {
                  empty: false,
                  cls: classifyM4Cell(key, p.predicted_value),
                  valText: formatNumber(p.predicted_value, cfg.dec),
                  rangeText: formatNumber(p.lower_bound, cfg.dec) + "\u2013" + formatNumber(p.upper_bound, cfg.dec),
                };
              }),
            };
          });
        },
        m4HorizonSummary: function () {
          const rep = this.forecastData;
          const horizons = rep && Array.isArray(rep.horizons) ? rep.horizons : [];
          return horizons.map((h) => {
            const dom = h.dominant_risk;
            const domScore = dom ? dom.score : 0;
            const rCls = m4RiskSeverityClass(domScore);
            return {
              horizonHours: h.horizon_hours,
              sqiText: h.predicted_sqi ? "SQI " + Math.round(h.predicted_sqi.score) : "\u2014",
              riskText: dom && domScore > 0 ? this.riskLabel(dom.kind) + " " + this.pct(domScore) + "%" : "Aman 0%",
              riskCls: rCls,
              confPct: this.pct(h.confidence),
            };
          });
        },
        m4ProvenanceCols: function () {
          return [
            {
              key: "analysis",
              title: "Analisis & Evaluasi Risiko",
              prov: this.analysisData ? this.analysisData.provenance : null,
              extraConf: null,
            },
            {
              key: "prescription",
              title: "Rekomendasi Tindakan",
              prov: this.prescriptionData ? this.prescriptionData.provenance : null,
              extraConf: this.prescriptionData ? this.prescriptionData.confidence : null,
            },
          ];
        },
      },
      expertComputed
    ),

    watch: {
      selectedDeviceId: function () {
        this.showAllAnomalies = false;
        if (this.tab === "ringkasan") this.loadSummaryCockpit();
        if (this.tab === "detail" && !this._openingDevice) {
          this.loadDetail();
          this.scheduleRender();
        }
        if (this.tab === "analisis") this.loadAnalysis();
      },
      anomalyParamFilter: function () {
        this.showAllAnomalies = false;
      },
      anomalySeverityFilter: function () {
        this.showAllAnomalies = false;
      },
      summaryChartParam: function () {
        if (this.tab === "ringkasan") this.loadSummaryMiniSeries();
      },
      selectedParam: function () {
        if (this.tab === "detail") this.loadDetail();
      },
      compareParam: function () {
        if (this.tab === "banding") this.loadCompare();
      },
      sidebarOpen: function (open) {
        document.body.classList.toggle("no-scroll", open);
      },
      tab: function (value) {
        const targetHash = "#/" + value;
        if (window.location.hash !== targetHash) {
          window.location.hash = targetHash;
        }
        if (value === "ringkasan") this.loadSummaryCockpit({ silent: Boolean(this.analysisData) });
        if (value === "detail" && !this._openingDevice) this.loadDetail();
        if (value === "banding") this.loadCompare();
        if (value === "analisis") this.loadAnalysis();
        if (value === "pakar") this.loadExpertAll();
        if (value === "plugins") this.loadPlugins();
        this.$nextTick(() => this.renderActiveChart());
      },
      detailSeries: function () {
        this.scheduleRender();
      },
      compareSeries: function () {
        this.scheduleRender();
      },
    },

    created: function () {
      this._loadToken = 0;
      this._detailToken = 0;
      this._compareToken = 0;
      this._openingDevice = false;
      this._historyChart = null;
      this._compareChart = null;
      this._forecastChart = null;
    },

    mounted: function () {
      this._onKeydown = (event) => {
        if (event.key === "Escape") {
          if (this.confirmDialog) this.cancelConfirm();
          else if (this.sidebarOpen) this.sidebarOpen = false;
        }
      };
      this._resizeTimer = null;
      this._onResize = () => {
        if (this._resizeTimer) clearTimeout(this._resizeTimer);
        this._resizeTimer = setTimeout(() => {
          this.resizeAllCharts();
        }, 160);
      };
      const initialTab = parseTabFromHash(
        window.location.hash,
        TABS.map(function (t) { return t.key; })
      );
      if (initialTab) this.tab = initialTab;
      this._onHashChange = () => {
        const keys = this.visibleTabs.map(function (t) { return t.key; });
        const next = parseTabFromHash(window.location.hash, keys);
        if (next && next !== this.tab) this.tab = next;
      };
      this._clockTimer = setInterval(() => {
        this.liveClock = formatClockWita(new Date());
      }, 1000);
      this._liveTimer = null;
      this._onVisibilityChange = () => {
        if (!document.hidden && this.liveEnabled && this.authUser && this.authToken) {
          this.liveTick();
        }
      };
      document.addEventListener("keydown", this._onKeydown);
      document.addEventListener("visibilitychange", this._onVisibilityChange);
      window.addEventListener("resize", this._onResize);
      window.addEventListener("hashchange", this._onHashChange);
      this.syncLiveTimer();
      if (this.authToken && this.authUser) {
        this.loadAll();
      } else {
        fetch("/api/v1/mode")
          .then((res) => (res.ok ? res.json() : null))
          .then((mode) => {
            if (mode && mode.auth_required === true) {
              this.demoAvailable = false;
              return;
            }
            if (mode && mode.auth_required === false) {
              this.demoAvailable = true;
              this.enterDemoMode();
              return;
            }
            return fetch("/api/auth/login", {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: "{}",
            }).then((authRes) => {
              if (authRes.status !== 404) {
                this.demoAvailable = false;
                return;
              }
              return fetch("/api/v1/devices").then((r) => {
                if (r.ok) {
                  this.demoAvailable = true;
                  this.enterDemoMode();
                }
              });
            });
          })
          .catch(() => {});
      }
    },

    beforeUnmount: function () {
      document.removeEventListener("keydown", this._onKeydown);
      document.removeEventListener("visibilitychange", this._onVisibilityChange);
      window.removeEventListener("resize", this._onResize);
      window.removeEventListener("hashchange", this._onHashChange);
      if (this._resizeTimer) clearTimeout(this._resizeTimer);
      if (this._m2ToastTimer) clearTimeout(this._m2ToastTimer);
      if (this._liveTimer) clearInterval(this._liveTimer);
      if (this._clockTimer) clearInterval(this._clockTimer);
      document.body.classList.remove("no-scroll");
      if (this._historyChart) {
        this._historyChart.dispose();
        this._historyChart = null;
      }
      if (this._compareChart) {
        this._compareChart.dispose();
        this._compareChart = null;
      }
      if (this._forecastChart) {
        this._forecastChart.dispose();
        this._forecastChart = null;
      }
      if (this._summaryChart) {
        this._summaryChart.dispose();
        this._summaryChart = null;
      }
      this.disposeMultiCharts();
    },

    methods: Object.assign(
      {
        startBusy: function () {
          this.pending += 1;
        },
        endBusy: function () {
          this.pending = Math.max(0, this.pending - 1);
        },
        refresh: function () {
          this.slidePresetWindowIfActive();
          this.loadAll();
        },
        toggleLive: function () {
          this.liveEnabled = !this.liveEnabled;
          try {
            window.localStorage.setItem(LIVE_KEY, String(this.liveEnabled));
          } catch (_) {
            /* abaikan jika localStorage diblokir */
          }
          this.syncLiveTimer();
          if (this.liveEnabled && this.authUser && this.authToken) {
            this.liveTick();
          }
        },
        syncLiveTimer: function () {
          if (this._liveTimer) {
            clearInterval(this._liveTimer);
            this._liveTimer = null;
          }
          if (this.liveEnabled) {
            this._liveTimer = setInterval(() => this.liveTick(), LIVE_INTERVAL_MS);
          }
        },
        slidePresetWindowIfActive: function () {
          if (this.rangePreset === "custom") return;
          const win = computePresetWindow(this.rangePreset, Date.now());
          if (!win) return;
          this.maxDateTime = toInputValue(win.to);
          this.fromInput = toInputValue(win.from);
          this.toInput = toInputValue(win.to);
          this.rangeFrom = win.from.toISOString();
          this.rangeTo = win.to.toISOString();
        },
        liveTick: function () {
          if (!this.liveEnabled || document.hidden) return;
          if (!this.authToken || !this.authUser) return;
          if (this.pending > 0 || this.allPending > 0 || this.confirmDialog) return;
          this.slidePresetWindowIfActive();
          this.loadAll({ silent: true });
        },
        roleLabel: function (role) {
          if (role === "Operator") return "Petani";
          if (role === "Viewer") return "Peneliti";
          if (role === "Admin") return "Admin";
          return role || "-";
        },
        switchAuthMode: function (mode) {
          this.authMode = mode;
          this.loginError = "";
          this.loginSuccess = "";
          if (mode === "forgot" && this.loginUsername && !this.forgotForm.username) {
            this.forgotForm.username = this.loginUsername;
          }
        },
        enterDemoMode: function () {
          this.loginError = "";
          this.loginNotice = "";
          this.loginSuccess = "";
          this.authToken = "demo";
          this.authUser = { username: "Mode Demo", role: "Viewer" };
          const allowed = this.visibleTabs.map(function (t) { return t.key; });
          const hashed = parseTabFromHash(window.location.hash, allowed);
          this.tab = hashed || "ringkasan";
          window.location.hash = "#/" + this.tab;
          this.loadAll();
        },
        login: async function () {
          if (this.loginBusy) return;
          this.loginBusy = true;
          this.loginError = "";
          this.loginNotice = "";
          this.loginSuccess = "";
          try {
            const res = await postJson("/api/auth/login", {
              username: this.loginUsername,
              password: this.loginPassword,
            });
            if (res.status === 404) {
              this.loginError = "Server autentikasi belum aktif. Jalankan server utama bersama dengan perintah: cargo run -p soil_server";
              return;
            }
            if (res.status >= 500) {
              this.loginError = "Server autentikasi sedang mengalami gangguan. Coba lagi beberapa saat lagi.";
              return;
            }
            if (!res.ok || !res.body || !res.body.success || !res.body.token || !res.body.user) {
              this.loginError = (res.body && res.body.message) || "Username atau password salah.";
              return;
            }
            this.authToken = res.body.token;
            this.authUser = res.body.user;
            saveStoredSession(this.authToken, this.authUser);
            this.loginPassword = "";
            this.tab = "ringkasan";
            this.dismissM2Msg();
            await this.loadAll();
          } catch (_) {
            this.loginError = "Gagal terhubung ke server autentikasi. Periksa koneksi jaringan lalu coba lagi.";
          } finally {
            this.loginBusy = false;
          }
        },
        registerAccount: async function () {
          if (this.loginBusy) return;
          this.loginBusy = true;
          this.loginError = "";
          this.loginNotice = "";
          this.loginSuccess = "";
          try {
            const res = await postJson("/api/auth/register", {
              username: this.registerForm.username,
              email: this.registerForm.email,
              password: this.registerForm.password,
              role: this.registerForm.role,
            });
            if (res.status === 404) {
              this.loginError = "Server pendaftaran belum aktif. Jalankan server utama bersama dengan perintah: cargo run -p soil_server";
              return;
            }
            if (!res.ok || !res.body || !res.body.success || !res.body.token || !res.body.user) {
              this.loginError = (res.body && res.body.message) || "Pendaftaran gagal.";
              return;
            }
            this.authToken = res.body.token;
            this.authUser = res.body.user;
            saveStoredSession(this.authToken, this.authUser);
            this.registerForm = { username: "", email: "", password: "", role: "Operator" };
            this.authMode = "login";
            this.tab = "ringkasan";
            this.dismissM2Msg();
            await this.loadAll();
          } catch (_) {
            this.loginError = "Gagal terhubung ke server registrasi. Periksa koneksi jaringan lalu coba lagi.";
          } finally {
            this.loginBusy = false;
          }
        },
        resetPassword: async function () {
          if (this.loginBusy) return;
          this.loginBusy = true;
          this.loginError = "";
          this.loginNotice = "";
          this.loginSuccess = "";
          try {
            const res = await postJson("/api/auth/forgot-password", {
              username: this.forgotForm.username,
              email: this.forgotForm.email,
              new_password: this.forgotForm.new_password,
            });
            if (res.status === 404) {
              this.loginError = "Server belum aktif. Jalankan server utama bersama dengan perintah: cargo run -p soil_server";
              return;
            }
            if (!res.ok || !res.body || !res.body.success) {
              this.loginError = (res.body && res.body.message) || "Gagal memperbarui password.";
              return;
            }
            this.loginUsername = this.forgotForm.username;
            this.loginPassword = "";
            this.forgotForm = { username: "", email: "", new_password: "" };
            this.authMode = "login";
            this.loginSuccess = res.body.message || "Password berhasil diperbarui. Silakan masuk.";
          } catch (_) {
            this.loginError = "Gagal terhubung ke server. Periksa koneksi jaringan lalu coba lagi.";
          } finally {
            this.loginBusy = false;
          }
        },
        logout: async function (silent, notice) {
          const tok = this.authToken;
          if (tok && tok !== "demo" && !silent) {
            try {
              await postJson("/api/auth/logout", {}, tok);
            } catch (_) {
              /* abaikan error jaringan saat logout */
            }
          }
          if (tok === "demo") this.demoAvailable = true;
          this.authToken = "";
          this.authUser = null;
          this.confirmDialog = null;
          this.devices = [];
          this.overview = null;
          this.alerts = [];
          this.latestByDevice = {};
          this.healthByDevice = {};
          this.m2State = { network_online: true, devices: [], offline_buffer: [], users: [] };
          this.loaded = false;
          this.error = "";
          this.errorDetail = "";
          this.loginError = "";
          this.loginSuccess = "";
          this.loginNotice = notice || "";
          this.dismissM2Msg();
          saveStoredSession("", null);
        },
        showM2Msg: function (msg, type) {
          if (this._m2ToastTimer) clearTimeout(this._m2ToastTimer);
          this.m2Msg = msg;
          this.m2MsgType = type || "ok";
          if (this.m2MsgType === "ok") {
            this._m2ToastTimer = setTimeout(() => {
              this.m2Msg = "";
            }, 5000);
          }
        },
        dismissM2Msg: function () {
          if (this._m2ToastTimer) clearTimeout(this._m2ToastTimer);
          this.m2Msg = "";
        },
        isSelfUser: function (u) {
          return Boolean(this.authUser && u && u.username === this.authUser.username);
        },
        cancelConfirm: function () {
          if (this.m2Busy) return;
          this.confirmDialog = null;
        },
        executeConfirm: async function () {
          if (!this.confirmDialog || typeof this.confirmDialog.onConfirm !== "function") return;
          const fn = this.confirmDialog.onConfirm;
          this.confirmDialog = null;
          await fn();
        },
        syncM2Drafts: function (st) {
          const iDrafts = {};
          const oDrafts = {};
          (st.devices || []).forEach((d) => {
            iDrafts[d.id] = d.sampling_interval_sec;
            oDrafts[d.id] = d.owner || "";
          });
          const rDrafts = {};
          (st.users || []).forEach((u) => {
            rDrafts[u.username] = u.role;
          });
          if (!this.regForm.owner_username && st.users && st.users.length) {
            this.regForm.owner_username = st.users[0].username;
          }
          this.intervalDrafts = iDrafts;
          this.ownerDrafts = oDrafts;
          this.roleDrafts = rDrafts;
        },
        runM2Action: async function (url, payload) {
          this.m2Busy = true;
          this.dismissM2Msg();
          try {
            const res = await postJson(url, payload, this.authToken);
            if (res.status === 401) {
              await this.logout(true, "Sesi Anda telah berakhir. Silakan masuk kembali.");
              return false;
            }
            const msg = (res.body && res.body.message) || (res.ok ? "Perubahan berhasil disimpan." : "Permintaan gagal diproses.");
            this.showM2Msg(msg, res.ok ? "ok" : "error");
            if (res.ok) await this.loadAll();
            return res.ok;
          } catch (_) {
            this.showM2Msg("Gagal menghubungi server. Periksa koneksi jaringan lalu coba lagi.", "error");
            return false;
          } finally {
            this.m2Busy = false;
          }
        },
        saveInterval: function (dev) {
          const sec = Number(this.intervalDrafts[dev.id]);
          this.runM2Action("/api/devices/interval", { device_id: dev.id, interval_sec: sec });
        },
        changeOwner: function (dev) {
          const nextOwner = this.ownerDrafts[dev.id] || "";
          this.runM2Action("/api/devices/owner", {
            device_id: dev.id,
            new_owner_username: nextOwner,
          });
        },
        requestRemoveDevice: function (dev) {
          this.confirmDialog = {
            title: "Hapus Perangkat " + dev.nama + "?",
            message: "Token perangkat " + dev.id + " akan dicabut, pemetaan petak dilepas, dan tindakan ini tidak dapat dibatalkan.",
            confirmLabel: "Ya, Hapus Perangkat",
            onConfirm: () => this.runM2Action("/api/devices/delete", { device_id: dev.id }),
          };
        },
        registerDevice: async function () {
          const f = this.regForm;
          const cleanId = String(f.device_id || "").trim();
          const cleanName = String(f.nama || "").trim() || cleanId;
          if (!cleanId) {
            this.showM2Msg("Kode Alat wajib diisi.", "error");
            return;
          }
          const cleanPlotId = String(f.plot_id || "").trim() ||
            ("PLOT-" + cleanId.toUpperCase().replace(/[^A-Z0-9-]+/g, "-"));
          const cleanPlotName = String(f.plot_name || "").trim() || ("Lahan " + cleanName);
          const cleanPlant = String(f.plant || "").trim() || "tanaman gambut";
          const owner = f.owner_username ||
            (this.m2State.users && this.m2State.users.length ? this.m2State.users[0].username : "");
          const ok = await this.runM2Action("/api/devices/register", {
            device_id: cleanId,
            nama: cleanName,
            tipe: String(f.tipe || "").trim() || "ESP32 + Wi-Fi HTTP",
            initial_interval_sec: Number(f.initial_interval_sec) || 15,
            owner_username: owner,
            plot_meta: {
              plot_id: cleanPlotId,
              name: cleanPlotName,
              latitude: -2.21,
              longitude: 113.92,
              area_ha: Number(f.area_ha) || 1.0,
              plant: cleanPlant,
            },
          });
          if (ok) {
            const nextNum = (this.m2State.devices ? this.m2State.devices.length : 1) + 1;
            this.regForm.device_id = "esp32-gambut-0" + nextNum;
            this.regForm.nama = "Alat Sensor Blok " + String.fromCharCode(64 + Math.min(nextNum, 26));
            this.regForm.plot_id = "";
            this.regForm.plot_name = "Lahan Gambut Blok " + String.fromCharCode(64 + Math.min(nextNum, 26));
          }
        },
        addUser: async function () {
          const ok = await this.runM2Action("/api/users/add", {
            username: this.newUserForm.username,
            email: this.newUserForm.email || null,
            password: this.newUserForm.password,
            role: this.newUserForm.role,
          });
          if (ok) {
            this.newUserForm.username = "";
            this.newUserForm.email = "";
            this.newUserForm.password = "";
          }
        },
        changeUserRole: function (u) {
          if (this.isSelfUser(u)) {
            this.showM2Msg("Tidak dapat mengubah peran akun Anda sendiri yang sedang aktif.", "error");
            return;
          }
          this.runM2Action("/api/users/role", {
            username: u.username,
            new_role: this.roleDrafts[u.username] || u.role,
          });
        },
        requestRemoveUser: function (u) {
          if (this.isSelfUser(u)) {
            this.showM2Msg("Tidak dapat menghapus akun Anda sendiri yang sedang aktif.", "error");
            return;
          }
          this.confirmDialog = {
            title: "Hapus Pengguna " + u.username + "?",
            message: "Akun dengan peran " + this.roleLabel(u.role) + " ini akan dihapus permanen dan sesi aktifnya dihentikan.",
            confirmLabel: "Ya, Hapus Pengguna",
            onConfirm: () => this.runM2Action("/api/users/delete", { username: u.username }),
          };
        },
        selectAlertPreset: function (key) {
          if (key === "custom") {
            this.alertPreset = "custom";
            return;
          }
          const found = ALERT_PRESETS.find(function (p) { return p.key === key; });
          if (!found) return;
          this.alertPreset = key;
          const now = new Date();
          const start = new Date(now.getTime() - found.hours * 3600000);
          this.maxDateTime = toInputValue(now);
          this.alertFromInput = toInputValue(start);
          this.alertToInput = toInputValue(now);
        },
        selectRangePreset: function (key) {
          this.rangePreset = key;
          if (key === "custom") {
            this.customRangeOpen = true;
            return;
          }
          this.customRangeOpen = false;
          const win = computePresetWindow(key, Date.now());
          if (!win) return;
          this.maxDateTime = toInputValue(win.to);
          this.fromInput = toInputValue(win.from);
          this.toInput = toInputValue(win.to);
          this.rangeFrom = win.from.toISOString();
          this.rangeTo = win.to.toISOString();
          if (this.tab === "detail") this.loadDetail();
          if (this.tab === "banding") this.loadCompare();
          if (this.tab === "analisis") this.loadAnalysis();
        },
        applyRange: function () {
          if (this.rangeError) return;
          const from = parseInputDate(this.fromInput);
          const to = parseInputDate(this.toInput);
          if (!from || !to) return;
          this.rangePreset = "custom";
          this.rangeFrom = from.toISOString();
          this.rangeTo = to.toISOString();
          if (this.tab === "detail") this.loadDetail();
          if (this.tab === "banding") this.loadCompare();
          if (this.tab === "analisis") this.loadAnalysis();
        },
        openDevice: function (deviceId) {
          this._openingDevice = true;
          this.detailSeries = null;
          this.selectedDeviceId = deviceId;
          this.tab = "detail";
          this.sidebarOpen = false;
          this.dismissM2Msg();
          this.$nextTick(() => {
            this._openingDevice = false;
            this.loadDetail();
            this.renderActiveChart();
          });
        },
        setTab: function (key) {
          this.tab = key;
          this.sidebarOpen = false;
          this.dismissM2Msg();
        },
        toggleSidebarCollapsed: function () {
          this.sidebarCollapsed = !this.sidebarCollapsed;
          try {
            window.localStorage.setItem("soil_sidebar_collapsed", this.sidebarCollapsed ? "1" : "0");
          } catch (_) {}
          setTimeout(() => {
            this.resizeAllCharts();
          }, 270);
        },
        toggleTheme: function () {
          this.theme = this.theme === "dark" ? "light" : "dark";
          document.documentElement.dataset.theme = this.theme;
          try {
            window.localStorage.setItem(THEME_KEY, this.theme);
          } catch (_) {
            /* abaikan jika localStorage tidak tersedia */
          }
          this.scheduleRender();
        },

        loadAll: async function (opts) {
          if (!this.authToken || !this.authUser) return;
          const silent = Boolean(opts && opts.silent);
          const token = ++this._loadToken;
          this.maxDateTime = toInputValue(new Date());
          if (!silent) {
            this.error = "";
            this.errorDetail = "";
            this.allPending += 1;
            this.startBusy();
          }
          try {
            const alertsFrom = new Date(Date.now() - MAX_RANGE_DAYS * 24 * 3600 * 1000).toISOString();
            const tok = this.authToken;
            const m2Promise = tok === "demo"
              ? Promise.resolve(null)
              : fetchJson("/api/state", true, tok);
            const results = await Promise.all([
              fetchJson("/api/v1/devices", false, tok),
              fetchJson("/api/v1/overview?hours=24", false, tok),
              fetchJson("/api/v1/alerts?from=" + encodeURIComponent(alertsFrom) + "&dedupe_secs=1800", false, tok),
              m2Promise,
            ]);
            if (token !== this._loadToken) return;

            let devices = Array.isArray(results[0]) ? results[0] : [];
            let overview = results[1] || null;
            let alerts = Array.isArray(results[2]) ? results[2] : [];
            if (results[3]) {
              this.m2State = results[3];
              if (results[3].current_user) {
                this.authUser = results[3].current_user;
                saveStoredSession(this.authToken, this.authUser);
              }
              if (!silent) this.syncM2Drafts(results[3]);
              const allowedIds = (results[3].devices || []).map(function (d) {
                return String(d.id || "").toLowerCase();
              });
              devices = devices.filter(function (d) {
                const id = String(d.device_id || "").toLowerCase();
                const ext = String(d.external_id || "").toLowerCase();
                return allowedIds.indexOf(id) !== -1 || (ext && allowedIds.indexOf(ext) !== -1);
              });
              const allowedPlots = devices
                .map(function (d) { return d.plot_id; })
                .filter(Boolean);
              if (overview && Array.isArray(overview.plots)) {
                overview = Object.assign({}, overview, {
                  plots: overview.plots.filter(function (p) {
                    return p && p.plot && allowedPlots.indexOf(p.plot.plot_id) !== -1;
                  }),
                });
              }
              alerts = alerts.filter(function (a) {
                return a && allowedPlots.indexOf(a.plot_id) !== -1;
              });
            }
            this.devices = devices;
            this.overview = overview;
            this.alerts = alerts;

            const stillThere = devices.some((d) => d.device_id === this.selectedDeviceId);
            if (!stillThere) this.selectedDeviceId = devices.length ? devices[0].device_id : "";
            this.updatedAt = (this.overview && this.overview.generated_at) || new Date().toISOString();
            if (silent) {
              this.error = "";
              this.errorDetail = "";
            }

            await this.loadDeviceStats(token);
            if (token !== this._loadToken) return;
            if (this.tab === "ringkasan" && devices.length) this.loadSummaryCockpit({ silent: true });
            if (this.tab === "detail" && devices.length) await this.loadDetail({ silent: silent });
            if (this.tab === "banding" && devices.length) await this.loadCompare({ silent: silent });
            if (this.tab === "analisis" && devices.length) await this.loadAnalysis({ silent: silent });
            if (this.tab === "pakar" && this.expertSubTab === "overview") await this.loadExpertOverview(silent);
            if (this.tab === "plugins") await this.loadPlugins(silent);
          } catch (error) {
            if (error && error.status === 401) {
              await this.logout(true, "Sesi Anda telah berakhir. Silakan masuk kembali.");
              return;
            }
            if (token === this._loadToken && !silent) {
              this.error = (error && (error.userMessage || error.message)) || "Terjadi kesalahan saat memuat data.";
              this.errorDetail = (error && error.technicalDetail) || "";
            }
          } finally {
            if (!silent) {
              this.allPending = Math.max(0, this.allPending - 1);
              this.endBusy();
            }
            if (token === this._loadToken) this.loaded = true;
          }
        },

        loadDeviceStats: async function (token) {
          const devices = this.devices.slice();
          const tok = this.authToken;
          const latestEntries = await Promise.all(devices.map(async (device) => {
            try {
              const latest = await fetchJson("/api/v1/devices/" + encodeURIComponent(device.device_id) + "/latest", true, tok);
              return [device.device_id, latest];
            } catch (_) {
              return [device.device_id, null];
            }
          }));
          const healthEntries = await Promise.all(devices.map(async (device) => {
            try {
              const health = await fetchJson("/api/v1/devices/" + encodeURIComponent(device.device_id) + "/health", true, tok);
              return [device.device_id, health];
            } catch (_) {
              return [device.device_id, null];
            }
          }));
          if (token !== this._loadToken) return;
          this.latestByDevice = Object.fromEntries(latestEntries);
          this.healthByDevice = Object.fromEntries(healthEntries);
        },

        loadDetail: async function (opts) {
          const silent = Boolean(opts && opts.silent);
          if (!this.selectedDeviceId || !this.authToken) {
            this.detailSeries = null;
            this.scheduleRender();
            return;
          }
          const token = ++this._detailToken;
          const deviceId = this.selectedDeviceId;
          const param = this.selectedParam;
          const from = this.rangeFrom;
          const to = this.rangeTo;

          if (!silent) {
            this.detailSeries = null;
            this.error = "";
            this.startBusy();
          }
          try {
            const series = await fetchJson(
              "/api/v1/devices/" + encodeURIComponent(deviceId) + "/series?param=" + param +
              "&from=" + encodeURIComponent(from) + "&to=" + encodeURIComponent(to),
              true,
              this.authToken
            );
            if (token !== this._detailToken) return;
            this.detailSeries = series;
          } catch (error) {
            if (token === this._detailToken && !silent) {
              this.detailSeries = null;
              this.error = (error && (error.userMessage || error.message)) || "Gagal memuat riwayat data.";
              this.errorDetail = (error && error.technicalDetail) || "";
            }
          } finally {
            if (!silent) this.endBusy();
            if (token === this._detailToken) this.scheduleRender();
          }
        },

        loadCompare: async function (opts) {
          const silent = Boolean(opts && opts.silent);
          if (!this.devices.length || !this.authToken) {
            this.compareSeries = {};
            return;
          }
          const token = ++this._compareToken;
          const param = this.compareParam;
          const from = this.rangeFrom;
          const to = this.rangeTo;
          const seriesQuery = "param=" + param + "&from=" + encodeURIComponent(from) +
            "&to=" + encodeURIComponent(to);

          if (!silent) {
            this.compareSeries = {};
            this.error = "";
            this.startBusy();
          }
          try {
            const tok = this.authToken;
            const results = await Promise.all(this.devices.map(async (device) => {
              try {
                const series = await fetchJson(
                  "/api/v1/devices/" + encodeURIComponent(device.device_id) + "/series?" + seriesQuery,
                  true,
                  tok
                );
                return [device.device_id, series];
              } catch (_) {
                return [device.device_id, null];
              }
            }));
            if (token !== this._compareToken) return;
            this.compareSeries = Object.fromEntries(results);
          } catch (error) {
            if (token === this._compareToken && !silent) {
              this.error = (error && (error.userMessage || error.message)) || "Gagal memuat data perbandingan.";
              this.errorDetail = (error && error.technicalDetail) || "";
            }
          } finally {
            if (!silent) this.endBusy();
            if (token === this._compareToken) this.scheduleRender();
          }
        },

        loadAnalysis: async function (opts) {
          const silent = Boolean(opts && opts.silent);
          if (!this.selectedDeviceId || !this.authToken) {
            this.analysisData = null;
            this.forecastData = null;
            this.prescriptionData = null;
            this.analysisSeries = null;
            return;
          }
          if (!silent) {
            this.analysisError = "";
            this.analysisErrorDetail = "";
            this.forecastError = "";
            this.prescriptionError = "";
            this.analysisLoading = true;
            this.startBusy();
          }
          const qs = "?from=" + encodeURIComponent(this.rangeFrom) +
            "&to=" + encodeURIComponent(this.rangeTo);
          const seriesQs = "?param=" + encodeURIComponent(this.analysisChartParam) +
            "&from=" + encodeURIComponent(this.rangeFrom) +
            "&to=" + encodeURIComponent(this.rangeTo);
          const base = "/api/v1/devices/" + encodeURIComponent(this.selectedDeviceId);
          const tok = this.authToken;
          try {
            const settled = await Promise.allSettled([
              fetchJson(base + "/analysis" + qs, false, tok),
              fetchJson(base + "/forecast" + qs, true, tok),
              fetchJson(base + "/prescription" + qs, true, tok),
              fetchJson(base + "/series" + seriesQs, true, tok),
            ]);
            if (settled[0].status === "rejected") throw settled[0].reason;
            this.analysisData = settled[0].value;
            if (settled[1].status === "fulfilled") {
              this.forecastData = settled[1].value;
              this.forecastError = "";
            } else if (!silent) {
              this.forecastData = null;
              const fErr = settled[1].reason;
              this.forecastError = (fErr && (fErr.userMessage || fErr.message)) || "Prakiraan sementara tidak tersedia.";
            }
            if (settled[2].status === "fulfilled") {
              this.prescriptionData = settled[2].value;
              this.prescriptionError = "";
            } else if (!silent) {
              this.prescriptionData = null;
              const pErr = settled[2].reason;
              this.prescriptionError = (pErr && (pErr.userMessage || pErr.message)) || "Rekomendasi sementara tidak tersedia.";
            }
            if (settled[3].status === "fulfilled") {
              this.analysisSeries = settled[3].value;
              this.analysisMultiSeries = Object.assign({}, this.analysisMultiSeries, {
                [this.analysisChartParam]: settled[3].value,
              });
            } else if (!silent) {
              this.analysisSeries = null;
            }
            if (this.analysisViewMode === "grid") {
              this.loadAnalysisMultiSeries();
            }
            if (typeof this.loadExpertOverview === "function" && (!this.expertRecommendations || !this.expertRecommendations.length)) {
              this.loadExpertOverview({ silent: true });
            }
          } catch (error) {
            if (!silent) {
              this.analysisData = null;
              this.forecastData = null;
              this.prescriptionData = null;
              this.analysisSeries = null;
              this.analysisError = (error && (error.userMessage || error.message)) || "Gagal memuat hasil analisis tanah.";
              this.analysisErrorDetail = (error && error.technicalDetail) || "";
            }
          } finally {
            if (!silent) {
              this.analysisLoading = false;
              this.endBusy();
            }
            this.scheduleRender();
          }
        },
        loadAnalysisSeriesOnly: async function () {
          if (!this.selectedDeviceId || !this.authToken) {
            this.analysisSeries = null;
            return;
          }
          const qs = "?param=" + encodeURIComponent(this.analysisChartParam) +
            "&from=" + encodeURIComponent(this.rangeFrom) +
            "&to=" + encodeURIComponent(this.rangeTo);
          try {
            this.analysisSeries = await fetchJson(
              "/api/v1/devices/" + encodeURIComponent(this.selectedDeviceId) + "/series" + qs,
              true,
              this.authToken
            );
          } catch (_) {
            this.analysisSeries = null;
          } finally {
            this.scheduleRender();
          }
        },
        setAnalysisChartParam: function (key) {
          if (this.analysisChartParam === key) return;
          this.analysisChartParam = key;
          this.loadAnalysisSeriesOnly();
        },
        setAnalysisChartMode: function (mode) {
          this.analysisChartMode = mode;
          this.scheduleRender();
        },

        sqiMeta: function (category) {
          const key = String(category || "").toLowerCase();
          const map = {
            excellent: { cls: "ok", text: "Sangat Baik", color: "#16a34a" },
            good: { cls: "ok", text: "Baik", color: "#0d9488" },
            moderate: { cls: "warn", text: "Sedang", color: "#d97706" },
            critical: { cls: "bad", text: "Kritis", color: "#dc2626" },
          };
          return map[key] || { cls: "info", text: category || "Info", color: "#2563eb" };
        },
        isNum: isNum,
        formatNumber: formatNumber,
        riskLabel: function (kind) {
          const labels = {
            waterlogging: "Genangan",
            dryness: "Kekeringan",
            ph_shift: "Pergeseran pH",
            ec_anomaly: "Anomali EC",
          };
          return labels[kind] || String(kind || "-");
        },
        riskLevelMeta: function (level) {
          const map = {
            low: { cls: "ok", text: "Rendah", color: "#16a34a" },
            medium: { cls: "warn", text: "Sedang", color: "#d97706" },
            high: { cls: "high", text: "Tinggi", color: "#ea580c" },
            critical: { cls: "bad", text: "Kritis", color: "#dc2626" },
          };
          return map[level] || { cls: "info", text: String(level || "-"), color: "#2563eb" };
        },
        dominantRiskMeta: function (risk) {
          if (!risk) return { text: "Tidak ada risiko dominan", cls: "none", empty: true };
          const scorePct = this.pct(risk.score);
          if (scorePct <= 0) return { text: "Tidak ada risiko dominan", cls: "none", empty: true };
          const label = this.riskLabel(risk.kind) + " " + scorePct + "%";
          if (scorePct >= 60) return { text: label, cls: "bad", empty: false };
          if (scorePct >= 30) return { text: label, cls: "warn", empty: false };
          return { text: label, cls: "none", empty: false };
        },
        formatParamRange: formatParamRange,
        localizeExpertText: localizeExpertText,
        slopeUnit: function (key) {
          const units = {
            moisture: "%/jam",
            temperature: "\u00b0C/jam",
            npk: "%/jam",
            ph: "pH/jam",
            ec: "mS/cm/jam",
          };
          return units[key] || "/jam";
        },
        shortId: shortId,
        trendDirectionMeta: function (dir) {
          return TREND_TXT[dir] || TREND_TXT.stable;
        },
        paramLabel: function (key) {
          return PARAM[key] ? PARAM[key].label : String(key || "-");
        },
        pct: function (v) {
          return isNum(v) ? clampPct(v * 100) : 0;
        },
        formatSigned: formatSigned,
        healthFor: function (device) {
          if (!device) return EMPTY_HEALTH;
          return this.healthByDevice[device.device_id] || EMPTY_HEALTH;
        },
        latestFor: function (device) {
          return device ? this.latestByDevice[device.device_id] || null : null;
        },
        devicesForPlot: function (plotId) {
          if (!plotId) return [];
          return this.devices.filter(function (device) { return device.plot_id === plotId; });
        },
        plotNameFor: function (plotId) {
          if (!plotId) return "\u2014";
          const plot = this.plotsById[plotId];
          return plot ? plot.name : "Plot " + shortId(plotId);
        },
        externalId: function (device) {
          return device && device.external_id ? device.external_id : "\u2014";
        },
        coordinates: function (device) {
          if (!device) return "\u2014";
          const plot = device.plot_id ? this.plotsById[device.plot_id] : null;
          const lat = isNum(device.latitude) ? device.latitude : plot && isNum(plot.latitude) ? plot.latitude : null;
          const lng = isNum(device.longitude) ? device.longitude : plot && isNum(plot.longitude) ? plot.longitude : null;
          return formatCoord(lat, lng);
        },
        plantName: function (device) {
          if (!device) return "\u2014";
          const plot = device.plot_id ? this.plotsById[device.plot_id] : null;
          return formatPlantLabel(device.plant || (plot && plot.plant) || "");
        },
        formatPlantLabel: formatPlantLabel,
        localizeText: localizeText,
        localizeAlertMessage: localizeAlertMessage,
        healthReason: function (row) {
          return healthReasonText(row);
        },
        formatDateTime: formatDateTime,
        timeAgo: timeAgo,
        formatValue: formatValue,
        formatArea: formatArea,
        thresholdText: thresholdText,
        alertLevelMeta: alertLevelMeta,
        alertFirstDeviceId: function (alert) {
          const list = this.devicesForPlot(alert && alert.plot_id);
          return list.length ? list[0].device_id : "";
        },
        alertDeviceLabel: function (alert) {
          const names = this.devicesForPlot(alert.plot_id).map(function (device) { return device.name; });
          return names.length ? names.join(", ") : "Perangkat belum tertaut";
        },
        axisLabel: function (iso, compact) {
          return axisLabel(iso, this.rangeInfo.hours, compact);
        },
        deviceColor: function (deviceId) {
          const index = this.devices.findIndex(function (d) { return d.device_id === deviceId; });
          return DEV_COLORS[(index >= 0 ? index : 0) % DEV_COLORS.length];
        },
        scheduleRender: function () {
          this.$nextTick(() => this.renderActiveChart());
        },
        loadSummaryCockpit: async function (opts) {
          const silent = Boolean(opts && opts.silent);
          if (!this.selectedDeviceId || !this.authToken) return;
          const devId = this.selectedDeviceId;
          const now = new Date();
          const from24 = new Date(now.getTime() - 24 * 3600000).toISOString();
          const to24 = now.toISOString();
          const qs = "?from=" + encodeURIComponent(from24) + "&to=" + encodeURIComponent(to24);
          const base = "/api/v1/devices/" + encodeURIComponent(devId);
          const tok = this.authToken;
          try {
            const settled = await Promise.allSettled([
              fetchJson(base + "/analysis" + qs, false, tok),
              fetchJson(base + "/forecast" + qs, true, tok),
              fetchJson(base + "/prescription" + qs, true, tok),
              fetchJson(base + "/series?param=" + encodeURIComponent(this.summaryChartParam) + "&from=" + encodeURIComponent(from24) + "&to=" + encodeURIComponent(to24), true, tok),
            ]);
            if (devId !== this.selectedDeviceId) return;
            if (settled[0].status === "fulfilled") {
              this.analysisData = settled[0].value;
              this.analysisError = "";
            }
            if (settled[1].status === "fulfilled") {
              this.forecastData = settled[1].value;
              this.forecastError = "";
            }
            if (settled[2].status === "fulfilled") {
              this.prescriptionData = settled[2].value;
              this.prescriptionError = "";
            } else if (!silent) {
              this.prescriptionData = null;
              const pErr = settled[2].reason;
              this.prescriptionError = (pErr && (pErr.userMessage || pErr.message)) || "Belum tersedia";
            }
            if (settled[3].status === "fulfilled") {
              this.summarySeries = settled[3].value;
            }
            if (typeof this.loadExpertOverview === "function" && (!this.expertRecommendations || !this.expertRecommendations.length)) {
              this.loadExpertOverview({ silent: true });
            }
          } finally {
            if (this.tab === "ringkasan") this.scheduleRender();
          }
        },
        loadSummaryMiniSeries: async function () {
          if (!this.selectedDeviceId || !this.authToken) return;
          const devId = this.selectedDeviceId;
          const now = new Date();
          const from24 = new Date(now.getTime() - 24 * 3600000).toISOString();
          const to24 = now.toISOString();
          try {
            const res = await fetchJson(
              "/api/v1/devices/" + encodeURIComponent(devId) + "/series?param=" +
              encodeURIComponent(this.summaryChartParam) + "&from=" + encodeURIComponent(from24) +
              "&to=" + encodeURIComponent(to24),
              true,
              this.authToken
            );
            if (devId === this.selectedDeviceId) {
              this.summarySeries = res;
              this.scheduleRender();
            }
          } catch (_) {
            if (devId === this.selectedDeviceId) this.summarySeries = null;
          }
        },
        setAnalysisViewMode: function (mode) {
          if (this.analysisViewMode === mode) return;
          this.analysisViewMode = mode;
          if (mode === "grid") {
            if (this._forecastChart) {
              this._forecastChart.dispose();
              this._forecastChart = null;
            }
            this.loadAnalysisMultiSeries();
          } else {
            this.disposeMultiCharts();
            this.scheduleRender();
          }
        },
        loadAnalysisMultiSeries: async function () {
          if (!this.selectedDeviceId || !this.authToken) return;
          const devId = this.selectedDeviceId;
          const tok = this.authToken;
          const qsBase = "&from=" + encodeURIComponent(this.rangeFrom) + "&to=" + encodeURIComponent(this.rangeTo);
          const params = ["moisture", "ph", "temperature", "ec", "npk"];
          const settled = await Promise.allSettled(
            params.map((pk) =>
              fetchJson("/api/v1/devices/" + encodeURIComponent(devId) + "/series?param=" + pk + qsBase, true, tok)
            )
          );
          if (devId !== this.selectedDeviceId) return;
          const nextMap = {};
          params.forEach((pk, idx) => {
            if (settled[idx].status === "fulfilled") nextMap[pk] = settled[idx].value;
          });
          this.analysisMultiSeries = nextMap;
          this.$nextTick(() => this.renderMultiCharts());
        },
        disposeMultiCharts: function () {
          if (this._multiCharts && typeof this._multiCharts === "object") {
            Object.keys(this._multiCharts).forEach((k) => {
              if (this._multiCharts[k]) this._multiCharts[k].dispose();
            });
          }
          this._multiCharts = {};
        },
        resizeAllCharts: function () {
          if (this._summaryChart) this._summaryChart.resize();
          if (this._historyChart) this._historyChart.resize();
          if (this._compareChart) this._compareChart.resize();
          if (this._forecastChart) this._forecastChart.resize();
          if (this._multiCharts && typeof this._multiCharts === "object") {
            Object.keys(this._multiCharts).forEach((k) => {
              if (this._multiCharts[k]) this._multiCharts[k].resize();
            });
          }
        },
        renderActiveChart: function () {
          if (this.tab === "ringkasan") this.renderSummaryMiniChartView();
          else if (this.tab === "detail") this.renderHistoryChart();
          else if (this.tab === "banding") this.renderCompareChart();
          else if (this.tab === "analisis") {
            if (this.analysisViewMode === "grid") this.renderMultiCharts();
            else this.renderForecastFanChartView();
          }
        },
        renderSummaryMiniChartView: function () {
          const el = this.$refs.summaryMiniChart;
          if (!el) return;
          if (this._summaryChart && this._summaryChart.getDom && this._summaryChart.getDom() !== el) {
            this._summaryChart.dispose();
            this._summaryChart = null;
          }
          const buckets = this.summarySeries && Array.isArray(this.summarySeries.buckets)
            ? this.summarySeries.buckets : [];
          if (!buckets.some((b) => isNum(b.mean))) {
            if (this._summaryChart) this._summaryChart.clear();
            return;
          }
          this._summaryChart = renderSummaryMiniChart(el, this._summaryChart, {
            buckets: buckets,
            paramKey: this.summaryChartParam,
            spanHours: 24,
            isDark: this.isDark,
          });
        },
        renderMultiCharts: function () {
          if (this.tab !== "analisis" || this.analysisViewMode !== "grid") return;
          if (!this._multiCharts) this._multiCharts = {};
          const keys = ["moisture", "ph", "temperature", "ec", "npk"];
          keys.forEach((pk) => {
            const raw = this.$refs["multiChart_" + pk];
            const el = Array.isArray(raw) ? raw[0] : raw;
            if (!el) return;
            if (this._multiCharts[pk] && this._multiCharts[pk].getDom && this._multiCharts[pk].getDom() !== el) {
              this._multiCharts[pk].dispose();
              this._multiCharts[pk] = null;
            }
            this._multiCharts[pk] = renderSmallMultipleChart(el, this._multiCharts[pk], {
              forecast: this.forecastData,
              series: this.analysisMultiSeries[pk] || null,
              paramKey: pk,
              spanHours: this.rangeInfo.hours,
              isDark: this.isDark,
              syncGroup: "soil-multi-sync",
            });
          });
        },
        renderForecastFanChartView: function () {
          const el = this.$refs.forecastChart;
          if (!el || !this.forecastData) return;
          if (this._forecastChart && this._forecastChart.getDom && this._forecastChart.getDom() !== el) {
            this._forecastChart.dispose();
            this._forecastChart = null;
          }
          this._forecastChart = renderForecastFanChart(el, this._forecastChart, {
            forecast: this.forecastData,
            series: this.analysisSeries,
            anomalies: this.analysisData ? this.analysisData.anomalies : [],
            paramKey: this.analysisChartParam,
            mode: this.analysisChartMode,
            spanHours: this.rangeInfo.hours,
            isDark: this.isDark,
          });
        },
        renderHistoryChart: function () {
          const el = this.$refs.historyChart;
          if (!el) return;
          if (this._historyChart && this._historyChart.getDom && this._historyChart.getDom() !== el) {
            this._historyChart.dispose();
            this._historyChart = null;
          }
          const buckets = this.detailSeries && Array.isArray(this.detailSeries.buckets)
            ? this.detailSeries.buckets : [];
          if (!buckets.some((bucket) => isNum(bucket.mean))) {
            if (this._historyChart) this._historyChart.clear();
            return;
          }
          if (!window.echarts) {
            this.error = "Pustaka grafik gagal dimuat. Periksa koneksi jaringan lalu muat ulang halaman.";
            return;
          }
          this._historyChart = createHistoryChart(el, this._historyChart, {
            buckets: buckets,
            paramKey: this.selectedParam,
            spanHours: this.rangeInfo.hours,
            isDark: this.isDark,
          });
        },
        renderCompareChart: function () {
          const el = this.$refs.compareChart;
          if (!el) return;
          if (this._compareChart && this._compareChart.getDom && this._compareChart.getDom() !== el) {
            this._compareChart.dispose();
            this._compareChart = null;
          }
          const devices = this.devices.slice();
          if (!devices.length) {
            if (this._compareChart) this._compareChart.clear();
            return;
          }
          if (!window.echarts) {
            this.error = "Pustaka grafik gagal dimuat. Periksa koneksi jaringan lalu muat ulang halaman.";
            return;
          }
          this._compareChart = createCompareChart(el, this._compareChart, {
            devices: devices,
            compareSeries: this.compareSeries,
            paramKey: this.compareParam,
            spanHours: this.rangeInfo.hours,
            isDark: this.isDark,
            deviceColor: (id) => this.deviceColor(id),
          });
        },
      },
      expertMethods,
      pluginsMethods
    ),
  });

  const { h } = window.Vue;

  const FALLBACK_LUCIDE = {
    LayoutDashboard: [
      ["rect", { width: "7", height: "9", x: "3", y: "3", rx: "1" }],
      ["rect", { width: "7", height: "5", x: "14", y: "3", rx: "1" }],
      ["rect", { width: "7", height: "9", x: "14", y: "12", rx: "1" }],
      ["rect", { width: "7", height: "5", x: "3", y: "16", rx: "1" }],
    ],
    Cpu: [
      ["rect", { width: "16", height: "16", x: "4", y: "4", rx: "2" }],
      ["rect", { width: "6", height: "6", x: "9", y: "9", rx: "1" }],
      ["path", { d: "M15 2v2M15 20v2M2 15h2M2 9h2M20 15h2M20 9h2M9 2v2M9 20v2" }],
    ],
    BarChart3: [
      ["path", { d: "M3 3v16a2 2 0 0 0 2 2h16" }],
      ["path", { d: "M18 17V9" }],
      ["path", { d: "M13 17V5" }],
      ["path", { d: "M8 17v-3" }],
    ],
    Activity: [
      ["path", { d: "M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2" }],
    ],
    TrendingUp: [
      ["polyline", { points: "22 7 13.5 15.5 8.5 10.5 2 17" }],
      ["polyline", { points: "16 7 22 7 22 13" }],
    ],
    Sprout: [
      ["path", { d: "M7 20h10" }],
      ["path", { d: "M10 20c5.5-2.5.8-6.4 3-10" }],
      ["path", { d: "M9.5 9.4c1.1.8 1.8 2.2 2.3 3.7-2 .4-3.5.4-4.8-.3-1.2-.6-2.3-1.9-3-4.2 2.8-.5 4.4 0 5.5.8z" }],
      ["path", { d: "M14.1 6a7 7 0 0 0-1.1 4c1.9-.1 3.3-.6 4.3-1.4 1-1 1.6-2.3 1.7-4.6-2.7.1-4 1-4.9 2z" }],
    ],
    Bell: [
      ["path", { d: "M6 8a6 6 0 0 1 12 0c0 7 3 9 3 9H3s3-2 3-9" }],
      ["path", { d: "M10.3 21a1.94 1.94 0 0 0 3.4 0" }],
    ],
    Blocks: [
      ["rect", { width: "7", height: "7", x: "14", y: "3", rx: "1" }],
      ["path", { d: "M10 21V8a1 1 0 0 0-1-1H4a1 1 0 0 0-1 1v12a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-5a1 1 0 0 0-1-1H3" }],
    ],
    SlidersHorizontal: [
      ["line", { x1: "21", x2: "14", y1: "4", y2: "4" }],
      ["line", { x1: "10", x2: "3", y1: "4", y2: "4" }],
      ["line", { x1: "21", x2: "12", y1: "12", y2: "12" }],
      ["line", { x1: "8", x2: "3", y1: "12", y2: "12" }],
      ["line", { x1: "21", x2: "16", y1: "20", y2: "20" }],
      ["line", { x1: "12", x2: "3", y1: "20", y2: "20" }],
      ["line", { x1: "14", x2: "14", y1: "2", y2: "6" }],
      ["line", { x1: "8", x2: "8", y1: "10", y2: "14" }],
      ["line", { x1: "16", x2: "16", y1: "18", y2: "22" }],
    ],
    Users: [
      ["path", { d: "M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" }],
      ["circle", { cx: "9", cy: "7", r: "4" }],
      ["path", { d: "M22 21v-2a4 4 0 0 0-3-3.87" }],
      ["path", { d: "M16 3.13a4 4 0 0 1 0 7.75" }],
    ],
    Calendar: [
      ["path", { d: "M8 2v4" }],
      ["path", { d: "M16 2v4" }],
      ["rect", { width: "18", height: "18", x: "3", y: "4", rx: "2" }],
      ["path", { d: "M3 10h18" }],
    ],
    ChevronDown: [["path", { d: "m6 9 6 6 6-6" }]],
    Check: [["path", { d: "M20 6 9 17l-5-5" }]],
    Sun: [
      ["circle", { cx: "12", cy: "12", r: "4" }],
      ["path", { d: "M12 2v2M12 20v2m-7.07-2.93 1.41-1.41M17.66 6.34l1.41-1.41M2 12h2M20 12h2m-4.34 5.66 1.41 1.41M4.93 4.93l1.41 1.41" }],
    ],
    Moon: [["path", { d: "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" }]],
    RefreshCw: [
      ["path", { d: "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" }],
      ["path", { d: "M21 3v5h-5" }],
      ["path", { d: "M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" }],
      ["path", { d: "M8 16H3v5" }],
    ],
    Menu: [
      ["line", { x1: "4", x2: "20", y1: "12", y2: "12" }],
      ["line", { x1: "4", x2: "20", y1: "6", y2: "6" }],
      ["line", { x1: "4", x2: "20", y1: "18", y2: "18" }],
    ],
    X: [
      ["path", { d: "M18 6 6 18" }],
      ["path", { d: "m6 6 12 12" }],
    ],
    ArrowLeft: [
      ["path", { d: "m12 19-7-7 7-7" }],
      ["path", { d: "M19 12H5" }],
    ],
    PanelLeftClose: [
      ["rect", { width: "18", height: "18", x: "3", y: "3", rx: "2" }],
      ["path", { d: "M9 3v18" }],
      ["path", { d: "m16 15-3-3 3-3" }],
    ],
    PanelLeftOpen: [
      ["rect", { width: "18", height: "18", x: "3", y: "3", rx: "2" }],
      ["path", { d: "M9 3v18" }],
      ["path", { d: "m14 9 3 3-3 3" }],
    ],
    ArrowUpRight: [
      ["path", { d: "M7 7h10v10" }],
      ["path", { d: "M7 17 17 7" }],
    ],
    LayoutGrid: [
      ["rect", { width: "7", height: "7", x: "3", y: "3", rx: "1" }],
      ["rect", { width: "7", height: "7", x: "14", y: "3", rx: "1" }],
      ["rect", { width: "7", height: "7", x: "14", y: "14", rx: "1" }],
      ["rect", { width: "7", height: "7", x: "3", y: "14", rx: "1" }],
    ],
    CheckCircle2: [
      ["circle", { cx: "12", cy: "12", r: "10" }],
      ["path", { d: "m9 12 2 2 4-4" }],
    ],
    Info: [
      ["circle", { cx: "12", cy: "12", r: "10" }],
      ["path", { d: "M12 16v-4" }],
      ["path", { d: "M12 8h.01" }],
    ],
  };

  function toKebab(str) {
    return String(str || "")
      .replace(/([a-z0-9])([A-Z])/g, "$1-$2")
      .replace(/([A-Za-z])([0-9])/g, "$1-$2")
      .toLowerCase();
  }

  app.component("lucide-icon", {
    props: {
      name: { type: String, required: true },
      size: { type: [Number, String], default: 18 },
      strokeWidth: { type: [Number, String], default: 1.85 },
    },
    render: function () {
      const lib = window.lucide || {};
      const icons = lib.icons || {};
      const kebab = toKebab(this.name);
      const def = icons[this.name] || icons[kebab] || lib[this.name] || FALLBACK_LUCIDE[this.name];
      let nodes = [];
      if (Array.isArray(def)) {
        if (def.length === 3 && typeof def[0] === "string" && Array.isArray(def[2])) {
          nodes = def[2];
        } else {
          nodes = def;
        }
      }
      return h(
        "svg",
        {
          xmlns: "http://www.w3.org/2000/svg",
          width: this.size,
          height: this.size,
          viewBox: "0 0 24 24",
          fill: "none",
          stroke: "currentColor",
          "stroke-width": this.strokeWidth,
          "stroke-linecap": "round",
          "stroke-linejoin": "round",
          "aria-hidden": "true",
        },
        nodes.map(function (node) {
          return Array.isArray(node) ? h(node[0], node[1] || {}) : null;
        })
      );
    },
  });

  app.component("time-range-picker", {
    props: {
      presets: { type: Array, required: true },
      activePreset: { type: String, required: true },
      rangeLabel: { type: String, default: "" },
      fromInput: { type: String, default: "" },
      toInput: { type: String, default: "" },
      maxDateTime: { type: String, default: "" },
      rangeError: { type: String, default: "" },
      isLoading: { type: Boolean, default: false },
      idPrefix: { type: String, default: "tp" },
    },
    emits: ["select-preset", "update:fromInput", "update:toInput", "apply"],
    data: function () {
      return { open: false, showCustom: false };
    },
    computed: {
      quickPresets: function () {
        return this.presets.filter(function (p) { return p.key !== "custom"; });
      },
      activeLabel: function () {
        if (this.activePreset === "custom") return "Kustom";
        const found = this.presets.find((p) => p.key === this.activePreset);
        return found ? found.label : "24 Jam";
      },
    },
    mounted: function () {
      this._onDocClick = (ev) => {
        if (this.open && this.$el && !this.$el.contains(ev.target)) {
          this.open = false;
        }
      };
      this._onKey = (ev) => {
        if (ev.key === "Escape" && this.open) this.open = false;
      };
      document.addEventListener("click", this._onDocClick);
      document.addEventListener("keydown", this._onKey);
    },
    beforeUnmount: function () {
      document.removeEventListener("click", this._onDocClick);
      document.removeEventListener("keydown", this._onKey);
    },
    methods: {
      toggle: function () {
        this.open = !this.open;
        if (this.open) this.showCustom = this.activePreset === "custom";
      },
      choosePreset: function (key) {
        this.showCustom = false;
        this.$emit("select-preset", key);
        this.open = false;
      },
      toggleCustom: function () {
        this.showCustom = !this.showCustom;
        if (this.showCustom) this.$emit("select-preset", "custom");
      },
      applyCustom: function () {
        this.$emit("apply");
        if (!this.rangeError) this.open = false;
      },
    },
    template: `
      <div class="time-picker">
        <button type="button" class="btn time-picker-trigger"
          :aria-expanded="open ? 'true' : 'false'"
          aria-haspopup="dialog"
          :title="'Rentang waktu: ' + rangeLabel"
          @click.stop="toggle">
          <lucide-icon name="Calendar" :size="15"></lucide-icon>
          <span>{{ activeLabel }}</span>
          <lucide-icon name="ChevronDown" :size="14" class="tp-caret" :class="{ open: open }"></lucide-icon>
        </button>

        <div v-if="open" class="time-picker-popover" role="dialog" aria-label="Pilih rentang waktu">
          <div class="tp-active-meta">
            <span>Rentang aktif</span>
            <strong class="mono-num">{{ rangeLabel }}</strong>
          </div>
          <div class="tp-list" role="listbox" aria-label="Preset rentang waktu">
            <button v-for="p in quickPresets" :key="idPrefix + '-' + p.key" type="button"
              class="tp-item" :class="{ active: activePreset === p.key }"
              :aria-selected="activePreset === p.key ? 'true' : 'false'"
              @click="choosePreset(p.key)">
              <span>{{ p.label }} terakhir</span>
              <lucide-icon v-if="activePreset === p.key" name="Check" :size="14"></lucide-icon>
            </button>
          </div>
          <div class="tp-divider"></div>
          <button type="button" class="tp-item tp-custom-toggle" :class="{ active: activePreset === 'custom' || showCustom }" @click="toggleCustom">
            <span>Rentang kustom (maks. 1 tahun)</span>
            <lucide-icon name="ChevronDown" :size="14" class="tp-caret" :class="{ open: showCustom }"></lucide-icon>
          </button>
          <div v-if="showCustom" class="tp-custom-form">
            <label class="tp-field">
              <span>Dari</span>
              <input :id="idPrefix + 'From'" :name="idPrefix + 'From'" type="datetime-local"
                :value="fromInput" :max="maxDateTime"
                @input="$emit('update:fromInput', $event.target.value)">
            </label>
            <label class="tp-field">
              <span>Sampai</span>
              <input :id="idPrefix + 'To'" :name="idPrefix + 'To'" type="datetime-local"
                :value="toInput" :max="maxDateTime"
                @input="$emit('update:toInput', $event.target.value)">
            </label>
            <p v-if="rangeError" class="toolbar-hint error" role="alert">{{ rangeError }}</p>
            <button type="button" class="btn btn-apply tp-apply" @click="applyCustom" :disabled="!!rangeError || isLoading">
              Terapkan rentang
            </button>
          </div>
        </div>
      </div>
    `,
  });

  app.mount("#app");
}
