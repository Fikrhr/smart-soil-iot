/* State dan aksi untuk tab Plugin Manager (Modul 6 — Dynamic & Static Plugins). */

import { fetchJson, postJson } from "./api.js";

function randomUuid() {
  if (window.crypto && typeof window.crypto.randomUUID === "function") {
    return window.crypto.randomUUID();
  }
  return "10000000-1000-4000-8000-100000000000".replace(/[018]/g, function (c) {
    return (c ^ (window.crypto.getRandomValues(new Uint8Array(1))[0] & (15 >> (c / 4)))).toString(16);
  });
}

function jitter(val, spread) {
  return val + (Math.random() - 0.5) * spread;
}

function npkCategoryFor(pct) {
  if (pct < 33.3) return "too_little";
  if (pct <= 66.6) return "ideal";
  return "too_much";
}

export function createPluginsData() {
  return {
    pluginsLoaded: false,
    pluginsBusy: false,
    pluginsUnavailable: false,
    pluginsError: "",
    pluginsActionBusyId: "",
    pluginsToast: "",
    pluginsRoot: "",
    pluginsList: [],
    pluginsRejected: [],
    pluginVersionDrafts: {},
    pluginTryForm: {
      moisture: 88,
      temperature: 27,
      ph: 4.2,
      ec: 0.6,
      npk: 50,
      samples: 30,
      plant: "nanas",
      stage: "vegetative",
    },
    pluginRunBusy: false,
    pluginRunResults: null,
    pluginsRootSource: "",
    pluginsRootFallback: "",
    pluginsStoredAvailable: false,
    pluginStoredForm: {
      plot_id: "",
      hours: 24,
      plant: "",
      stage: "vegetative",
    },
    pluginStoredBusy: false,
    pluginStoredError: "",
    pluginStoredResults: null,
  };
}

const STORED_HOURS = Object.freeze([
  Object.freeze({ value: 1, label: "1 jam terakhir" }),
  Object.freeze({ value: 6, label: "6 jam terakhir" }),
  Object.freeze({ value: 24, label: "24 jam terakhir" }),
  Object.freeze({ value: 168, label: "7 hari terakhir" }),
  Object.freeze({ value: 720, label: "30 hari terakhir" }),
]);

function runResultsFrom(body) {
  return {
    source: body.source || null,
    analyses: Array.isArray(body.analyses) ? body.analyses : [],
    recommendations: Array.isArray(body.recommendations) ? body.recommendations : [],
  };
}

export const pluginsMethods = {
  pluginOriginText: function (origin) {
    if (!origin) return "not loaded";
    return origin.type === "static" ? "static (compiled in)" : "dynamic";
  },
  pluginStateBadge: function (state) {
    const map = {
      enabled: { cls: "ok", text: "enabled" },
      disabled: { cls: "none", text: "disabled" },
      unloaded: { cls: "warn", text: "unloaded" },
      validated: { cls: "warn", text: "validated" },
      failed: { cls: "bad", text: "failed" },
    };
    return map[state] || { cls: "info", text: String(state || "unknown") };
  },
  pluginKindText: function (kind) {
    return String(kind || "analytics").replace(/_/g, " ").toUpperCase();
  },
  loadPlugins: async function (silent) {
    if (!silent) {
      this.pluginsBusy = true;
      this.pluginsError = "";
    }
    try {
      const data = await fetchJson("/api/v1/plugins", false, this.authToken);
      this.pluginsUnavailable = false;
      this.pluginsLoaded = true;
      this.pluginsRoot = (data && data.root) || "";
      this.pluginsRootSource = (data && data.root_source) || "";
      this.pluginsRootFallback = (data && data.root_fallback) || "";
      this.pluginsStoredAvailable = !!(data && data.stored_readings);
      this.ensurePluginStoredPlot();
      this.pluginsList = Array.isArray(data && data.plugins) ? data.plugins : [];
      this.pluginsRejected = Array.isArray(data && data.rejected) ? data.rejected : [];
      const drafts = {};
      this.pluginsList.forEach(function (p) {
        drafts[p.id] = p.active_version || (p.available_versions && p.available_versions[0]) || "";
      });
      this.pluginVersionDrafts = drafts;
    } catch (err) {
      if (err && err.status === 404) {
        this.pluginsUnavailable = true;
      } else if (!silent) {
        this.pluginsError = (err && (err.userMessage || err.message)) || "Gagal memuat daftar plugin.";
      }
    } finally {
      if (!silent) this.pluginsBusy = false;
    }
  },
  rescanPlugins: async function () {
    this.pluginsBusy = true;
    this.pluginsToast = "";
    this.pluginsError = "";
    try {
      const res = await postJson("/api/v1/plugins/scan", {}, this.authToken);
      if (!res.ok) {
        this.pluginsError = (res.body && res.body.error) || "Gagal memindai folder plugin.";
        return;
      }
      const r = res.body || {};
      const loadedCount = Array.isArray(r.loaded) ? r.loaded.length : 0;
      const failedKeys = r.failed ? Object.keys(r.failed) : [];
      let msg = "Loaded " + loadedCount;
      if (failedKeys.length) msg += ", failed: " + failedKeys.join(", ");
      if (r.rejected) msg += ", rejected " + r.rejected;
      this.pluginsToast = msg;
      await this.loadPlugins(true);
    } catch (_) {
      this.pluginsError = "Gagal terhubung ke layanan Plugin Manager.";
    } finally {
      this.pluginsBusy = false;
    }
  },
  runPluginAction: async function (pluginId, action) {
    this.pluginsActionBusyId = pluginId + ":" + action;
    this.pluginsToast = "";
    this.pluginsError = "";
    try {
      let url = "/api/v1/plugins/" + encodeURIComponent(pluginId) + "/" + encodeURIComponent(action);
      if (action === "activate") {
        const ver = this.pluginVersionDrafts[pluginId] || "";
        url = "/api/v1/plugins/" + encodeURIComponent(pluginId) + "/versions/" + encodeURIComponent(ver);
      }
      const res = await postJson(url, {}, this.authToken);
      if (!res.ok) {
        this.pluginsError = (res.body && res.body.error) || "Aksi plugin gagal.";
        return;
      }
      const ver = res.body && res.body.version ? " (" + res.body.version + ")" : "";
      this.pluginsToast = pluginId + ": " + action + " done" + ver;
      await this.loadPlugins(true);
    } catch (_) {
      this.pluginsError = "Gagal menjalankan aksi plugin.";
    } finally {
      this.pluginsActionBusyId = "";
    }
  },
  runEnabledPlugins: async function () {
    this.pluginRunBusy = true;
    this.pluginsError = "";
    this.pluginsToast = "";
    try {
      const f = this.pluginTryForm;
      const n = Math.max(1, Math.min(500, Number(f.samples) || 30));
      const plotId = randomUuid();
      const deviceId = randomUuid();
      const now = Date.now();
      const readings = Array.from({ length: n }, function (_, i) {
        const npk = Math.min(100, Math.max(0, jitter(Number(f.npk), 2)));
        return {
          device_id: deviceId,
          plot_id: plotId,
          ts: new Date(now - (n - i) * 60000).toISOString(),
          moisture_pct: Math.min(100, Math.max(0, jitter(Number(f.moisture), 2))),
          temperature_c: jitter(Number(f.temperature), 0.6),
          npk_pct: npk,
          npk_category: npkCategoryFor(npk),
          ph: jitter(Number(f.ph), 0.1),
          ec_ms_cm: Math.max(0, jitter(Number(f.ec), 0.05)),
          quality: "good",
        };
      });
      const payload = {
        window: {
          plot_id: plotId,
          from: readings[0].ts,
          to: new Date(now).toISOString(),
          readings: readings,
        },
        plant: (f.plant || "").trim() || "nanas",
        stage: f.stage || "vegetative",
      };
      const res = await postJson("/api/v1/plugins/run", payload, this.authToken);
      if (!res.ok) {
        this.pluginsError = (res.body && res.body.error) || "Gagal menjalankan plugin aktif.";
        return;
      }
      this.pluginRunResults = runResultsFrom(res.body || {});
      await this.loadPlugins(true);
    } catch (_) {
      this.pluginsError = "Gagal menghubungi layanan eksekusi plugin.";
    } finally {
      this.pluginRunBusy = false;
    }
  },
  pluginStoredHours: function () {
    return STORED_HOURS;
  },
  pluginPlotOptions: function () {
    const seen = {};
    return (this.devices || []).reduce(function (acc, d) {
      if (!d || !d.plot_id || seen[d.plot_id]) return acc;
      seen[d.plot_id] = true;
      const label = (d.name || d.external_id || d.plot_id) + (d.region ? " \u2014 " + d.region : "");
      return acc.concat([{ plot_id: d.plot_id, label: label, plant: d.plant || "" }]);
    }, []);
  },
  ensurePluginStoredPlot: function () {
    const options = this.pluginPlotOptions();
    const form = this.pluginStoredForm;
    const known = options.some(function (o) { return o.plot_id === form.plot_id; });
    if (!known && options.length) {
      form.plot_id = options[0].plot_id;
      this.syncPluginStoredPlant();
    }
  },
  syncPluginStoredPlant: function () {
    const form = this.pluginStoredForm;
    const option = this.pluginPlotOptions().find(function (o) { return o.plot_id === form.plot_id; });
    if (option && option.plant) form.plant = option.plant;
  },
  pluginRootSourceText: function (source) {
    const map = {
      argument: "argumen command line",
      environment: "variabel M6_PLUGIN_DIR",
      default: "folder bawaan",
    };
    return map[source] || "";
  },
  pluginRunSourceText: function (source) {
    if (!source) return "";
    if (source.kind === "stored") {
      return "Sumber: database \u00b7 " + source.readings + " pembacaan \u00b7 " +
        this.formatDateTime(source.from) + " \u2014 " + this.formatDateTime(source.to);
    }
    return "Sumber: data contoh \u00b7 " + source.readings + " pembacaan, bukan dari database";
  },
  runStoredPlugins: async function () {
    const form = this.pluginStoredForm;
    if (!form.plot_id) {
      this.pluginStoredError = "Pilih petak terlebih dahulu.";
      return;
    }
    this.pluginStoredBusy = true;
    this.pluginStoredError = "";
    this.pluginStoredResults = null;
    try {
      const payload = {
        plot_id: form.plot_id,
        hours: Number(form.hours) || 24,
        plant: (form.plant || "").trim() || "nanas",
        stage: form.stage || "vegetative",
      };
      const res = await postJson("/api/v1/plugins/run/stored", payload, this.authToken);
      if (res.status === 404) {
        this.pluginStoredError = "Belum ada pembacaan tersimpan untuk petak ini pada rentang waktu yang dipilih.";
        return;
      }
      if (res.status === 503) {
        this.pluginStoredError = "Server belum menyambungkan sumber data tersimpan ke Plugin Manager.";
        return;
      }
      if (!res.ok) {
        this.pluginStoredError = (res.body && res.body.error) || "Gagal menjalankan plugin pada data tersimpan.";
        return;
      }
      this.pluginStoredResults = runResultsFrom(res.body || {});
      await this.loadPlugins(true);
    } catch (_) {
      this.pluginStoredError = "Gagal menghubungi layanan eksekusi plugin.";
    } finally {
      this.pluginStoredBusy = false;
    }
  },
};
