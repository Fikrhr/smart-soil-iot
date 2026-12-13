/* Modul grafik terpadu berbasis Apache ECharts 5 (Riwayat, Perbandingan, & Prakiraan Multi-Horizon). */

import { M4_PARAM, PARAM } from "./constants.js";
import {
  classifyM4Cell,
  formatDateTime,
  formatEChartsAxisTime,
  formatNumber,
  formatValue,
  isNum,
} from "./pure.js";

function readCssToken(name, fallback) {
  try {
    const val = window.getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    return val || fallback;
  } catch (_) {
    return fallback;
  }
}

function escapeTipHtml(text) {
  return String(text == null ? "" : text)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function getChartTheme(isDark) {
  return {
    ink: readCssToken("--text", isDark ? "#edf5ef" : "#18221b"),
    muted: readCssToken("--muted", isDark ? "#a3b2a7" : "#4c5b51"),
    grid: readCssToken("--line", isDark ? "#29362d" : "#dfe8e1"),
    surface: readCssToken("--card", isDark ? "#1a241c" : "#ffffff"),
    borderStrong: readCssToken("--line-strong", isDark ? "#3a4a40" : "#cbd9cf"),
    accent: readCssToken("--accent", isDark ? "#3f9e67" : "#2f7d4f"),
    warn: readCssToken("--seg-warn", isDark ? "#f59e0b" : "#d97706"),
    bad: readCssToken("--seg-bad", isDark ? "#ef4444" : "#dc2626"),
  };
}

function yTickLabel(value, cfg) {
  const num = formatNumber(Number(value), cfg.dec);
  return cfg.unit ? num + " " + cfg.unit : num;
}

function actualSpanHours(timestamps, fallbackHours) {
  if (!timestamps || timestamps.length < 2) return fallbackHours;
  const first = Date.parse(timestamps[0]);
  const last = Date.parse(timestamps[timestamps.length - 1]);
  if (!Number.isFinite(first) || !Number.isFinite(last) || last <= first) return fallbackHours;
  return Math.max(1, (last - first) / 3600000);
}

function buildParamThresholds(paramKey, theme, yVals) {
  const cfg = PARAM[paramKey];
  if (!cfg) return [];
  const raw = [];
  if (cfg.lowWarn != null) raw.push({ value: cfg.lowWarn, kind: "warn", label: "Waspada " + formatNumber(cfg.lowWarn, cfg.dec) });
  if (cfg.highWarn != null) raw.push({ value: cfg.highWarn, kind: "warn", label: "Waspada " + formatNumber(cfg.highWarn, cfg.dec) });
  if (cfg.lowBad != null) raw.push({ value: cfg.lowBad, kind: "bad", label: "Bahaya " + formatNumber(cfg.lowBad, cfg.dec) });
  if (cfg.highBad != null) raw.push({ value: cfg.highBad, kind: "bad", label: "Bahaya " + formatNumber(cfg.highBad, cfg.dec) });
  if (!raw.length || !yVals.length) return [];

  const minV = Math.min.apply(null, yVals);
  const maxV = Math.max.apply(null, yVals);
  const span = Math.max(maxV - minV, Math.abs(maxV) * 0.2, 1);
  const loBound = minV - span * 0.45;
  const hiBound = maxV + span * 0.45;

  return raw
    .filter((t) => t.value >= loBound && t.value <= hiBound)
    .map((t) => {
      const color = t.kind === "bad" ? theme.bad : theme.warn;
      return {
        yAxis: t.value,
        lineStyle: { color: color, type: "dashed", width: 1.2 },
        label: {
          formatter: t.label,
          position: "insideEndTop",
          color: color,
          fontSize: 10.5,
          fontWeight: 600,
          backgroundColor: theme.surface,
          padding: [1, 4],
          borderRadius: 3,
        },
      };
    });
}

const CHART_FONT = '"Plus Jakarta Sans", system-ui, -apple-system, sans-serif';

export function buildAgronomicMarkArea(paramKey, isDark) {
  const okBg = isDark ? "rgba(34, 197, 94, 0.09)" : "rgba(22, 163, 74, 0.08)";
  const warnBg = isDark ? "rgba(245, 158, 11, 0.08)" : "rgba(217, 119, 6, 0.06)";
  const badBg = isDark ? "rgba(239, 68, 68, 0.10)" : "rgba(220, 38, 38, 0.065)";
  const bands = [];
  if (paramKey === "moisture") {
    bands.push([{ yAxis: 0, itemStyle: { color: badBg } }, { yAxis: 45 }]);
    bands.push([{ yAxis: 45, itemStyle: { color: okBg } }, { yAxis: 75 }]);
    bands.push([{ yAxis: 75, itemStyle: { color: warnBg } }, { yAxis: 85 }]);
    bands.push([{ yAxis: 85, itemStyle: { color: badBg } }, { yAxis: 100 }]);
  } else if (paramKey === "ph") {
    bands.push([{ yAxis: 0, itemStyle: { color: badBg } }, { yAxis: 3.5 }]);
    bands.push([{ yAxis: 3.5, itemStyle: { color: okBg } }, { yAxis: 5.5 }]);
    bands.push([{ yAxis: 5.5, itemStyle: { color: badBg } }, { yAxis: 14 }]);
  } else if (paramKey === "ec") {
    bands.push([{ yAxis: 0, itemStyle: { color: okBg } }, { yAxis: 1.0 }]);
    bands.push([{ yAxis: 1.0, itemStyle: { color: warnBg } }, { yAxis: 2.0 }]);
    bands.push([{ yAxis: 2.0, itemStyle: { color: badBg } }, { yAxis: 50 }]);
  } else if (paramKey === "temperature") {
    bands.push([{ yAxis: 20, itemStyle: { color: okBg } }, { yAxis: 32 }]);
    bands.push([{ yAxis: 32, itemStyle: { color: warnBg } }, { yAxis: 36 }]);
    bands.push([{ yAxis: 36, itemStyle: { color: badBg } }, { yAxis: 80 }]);
  } else if (paramKey === "npk") {
    bands.push([{ yAxis: 0, itemStyle: { color: warnBg } }, { yAxis: 33.3 }]);
    bands.push([{ yAxis: 33.3, itemStyle: { color: okBg } }, { yAxis: 66.7 }]);
    bands.push([{ yAxis: 66.7, itemStyle: { color: warnBg } }, { yAxis: 100 }]);
  }
  return bands.length ? { silent: true, data: bands } : undefined;
}

function sharedTooltipStyle(theme) {
  return {
    trigger: "axis",
    backgroundColor: theme.surface,
    borderColor: theme.borderStrong,
    borderWidth: 1,
    padding: [9, 12],
    textStyle: { color: theme.ink, fontSize: 12, fontFamily: CHART_FONT },
    axisPointer: { type: "line", lineStyle: { color: theme.muted, width: 1, type: "dashed" } },
  };
}

function sharedExportToolbox(filename, theme) {
  return {
    top: -2,
    right: 6,
    feature: {
      saveAsImage: {
        title: "Unduh PNG",
        name: filename,
        pixelRatio: 2,
        backgroundColor: theme.surface,
      },
    },
    iconStyle: { borderColor: theme.muted },
    emphasis: { iconStyle: { borderColor: theme.accent } },
  };
}

export function createHistoryChart(el, existingInstance, opts) {
  if (!el || !window.echarts) return existingInstance || null;

  let instance = existingInstance;
  if (!instance) {
    instance = window.echarts.init(el, null, { renderer: "canvas" });
  }

  const { buckets, paramKey, spanHours, isDark } = opts;
  const cfg = PARAM[paramKey];
  const valid = Array.isArray(buckets) ? buckets.filter((b) => isNum(b.mean)) : [];
  if (!cfg || !valid.length) {
    instance.clear();
    return instance;
  }

  const theme = getChartTheme(isDark);
  const labelSpan = actualSpanHours(valid.map((b) => b.start), spanHours);
  const lineData = valid.map((b) => [Date.parse(b.start), Number(b.mean.toFixed(cfg.dec + 1))]);
  const byTs = new Map(valid.map((b) => [Date.parse(b.start), b]));
  const yVals = valid.map((b) => b.mean);
  const markLines = buildParamThresholds(paramKey, theme, yVals);
  const isCompact = (el.clientWidth || window.innerWidth) < 520;

  instance.setOption({
    animationDuration: 220,
    backgroundColor: "transparent",
    grid: { top: 34, right: 16, bottom: 28, left: isCompact ? 56 : 66 },
    toolbox: sharedExportToolbox("smart-soil-riwayat-" + paramKey + "-" + Math.round(spanHours || 24) + "h", theme),
    tooltip: Object.assign(sharedTooltipStyle(theme), {
      formatter: function (params) {
        const items = Array.isArray(params) ? params : [params];
        if (!items.length) return "";
        const ts = Array.isArray(items[0].value) ? items[0].value[0] : items[0].axisValue;
        const b = byTs.get(ts);
        let html = '<div style="font-weight:650;margin-bottom:4px;">' + escapeTipHtml(formatDateTime(new Date(ts).toISOString())) + "</div>";
        const val = Array.isArray(items[0].value) ? items[0].value[1] : items[0].value;
        html += '<div style="display:flex;justify-content:space-between;gap:14px;">' +
          '<span><span style="display:inline-block;width:8px;height:8px;border-radius:50%;background:' + cfg.color + ';margin-right:6px;"></span>' + escapeTipHtml(cfg.label) + "</span>" +
          '<b style="font-variant-numeric:tabular-nums;">' + escapeTipHtml(formatValue(paramKey, val)) + "</b></div>";
        if (b && isNum(b.min) && isNum(b.max) && b.count > 1) {
          html += '<div style="font-size:11px;color:' + theme.muted + ';margin-top:4px;font-variant-numeric:tabular-nums;">' +
            "Rentang: " + escapeTipHtml(formatNumber(b.min, cfg.dec)) + " \u2013 " + escapeTipHtml(formatNumber(b.max, cfg.dec)) +
            (cfg.unit ? " " + escapeTipHtml(cfg.unit) : "") + " (" + b.count + " sampel)</div>";
        }
        return html;
      },
    }),
    xAxis: {
      type: "time",
      splitNumber: isCompact ? 4 : 6,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: true, lineStyle: { color: theme.grid } },
      axisLabel: {
        color: theme.muted,
        fontSize: 11,
        fontFamily: CHART_FONT,
        hideOverlap: true,
        formatter: function (val) { return formatEChartsAxisTime(val, labelSpan); },
      },
    },
    yAxis: {
      type: "value",
      scale: true,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { lineStyle: { color: theme.grid } },
      axisLabel: {
        color: theme.muted,
        fontSize: 11,
        fontFamily: CHART_FONT,
        formatter: function (v) { return yTickLabel(v, cfg); },
      },
    },
    series: [{
      name: cfg.label,
      type: "line",
      data: lineData,
      smooth: 0.22,
      showSymbol: valid.length <= 40,
      symbol: "circle",
      symbolSize: 5,
      itemStyle: { color: cfg.color, borderColor: theme.surface, borderWidth: 1.5 },
      lineStyle: { color: cfg.color, width: 2.3 },
      areaStyle: {
        color: {
          type: "linear",
          x: 0, y: 0, x2: 0, y2: 1,
          colorStops: [
            { offset: 0, color: isDark ? "rgba(63, 158, 103, 0.22)" : "rgba(47, 125, 79, 0.16)" },
            { offset: 1, color: "rgba(47, 125, 79, 0.00)" },
          ],
        },
      },
      markArea: buildAgronomicMarkArea(paramKey, isDark),
      markLine: markLines.length ? { silent: true, symbol: "none", data: markLines } : undefined,
    }],
  }, true);

  instance.resize();
  return instance;
}

export function createCompareChart(el, existingInstance, opts) {
  if (!el || !window.echarts) return existingInstance || null;

  let instance = existingInstance;
  if (!instance) {
    instance = window.echarts.init(el, null, { renderer: "canvas" });
  }

  const { devices, compareSeries, paramKey, spanHours, isDark, deviceColor } = opts;
  const cfg = PARAM[paramKey];
  if (!cfg || !Array.isArray(devices) || !devices.length) {
    instance.clear();
    return instance;
  }

  const allTs = [];
  const allVals = [];
  const theme = getChartTheme(isDark);

  const seriesList = devices.map((device) => {
    const series = compareSeries[device.device_id];
    const buckets = series && Array.isArray(series.buckets)
      ? series.buckets.filter((b) => isNum(b.mean)) : [];
    const points = buckets.map((b) => {
      allTs.push(b.start);
      allVals.push(b.mean);
      return [Date.parse(b.start), Number(b.mean.toFixed(cfg.dec + 1))];
    });
    const color = deviceColor(device.device_id);
    return {
      name: device.name,
      type: "line",
      data: points,
      smooth: 0.2,
      showSymbol: points.length <= 40,
      symbol: "circle",
      symbolSize: 5,
      itemStyle: { color: color, borderColor: theme.surface, borderWidth: 1.5 },
      lineStyle: { color: color, width: 2.2 },
    };
  });

  if (!allVals.length) {
    instance.clear();
    return instance;
  }

  allTs.sort((a, b) => Date.parse(a) - Date.parse(b));
  const labelSpan = actualSpanHours(allTs, spanHours);
  const markLines = buildParamThresholds(paramKey, theme, allVals);
  if (markLines.length && seriesList.length) {
    seriesList[0].markLine = { silent: true, symbol: "none", data: markLines };
  }
  const isCompact = (el.clientWidth || window.innerWidth) < 520;

  instance.setOption({
    animationDuration: 220,
    backgroundColor: "transparent",
    grid: { top: 44, right: 16, bottom: 28, left: isCompact ? 56 : 66 },
    legend: {
      top: 0,
      left: 4,
      type: "scroll",
      itemWidth: 14,
      itemHeight: 8,
      textStyle: { color: theme.muted, fontSize: 12, fontFamily: CHART_FONT },
    },
    toolbox: sharedExportToolbox("smart-soil-perbandingan-" + paramKey + "-" + Math.round(spanHours || 24) + "h", theme),
    tooltip: Object.assign(sharedTooltipStyle(theme), {
      formatter: function (params) {
        const items = Array.isArray(params) ? params : [params];
        if (!items.length) return "";
        const ts = Array.isArray(items[0].value) ? items[0].value[0] : items[0].axisValue;
        let html = '<div style="font-weight:650;margin-bottom:5px;">' + escapeTipHtml(formatDateTime(new Date(ts).toISOString())) + "</div>";
        items.forEach(function (it) {
          const val = Array.isArray(it.value) ? it.value[1] : it.value;
          if (!isNum(val)) return;
          html += '<div style="display:flex;justify-content:space-between;gap:14px;margin-top:2px;">' +
            '<span><span style="display:inline-block;width:8px;height:8px;border-radius:50%;background:' + it.color + ';margin-right:6px;"></span>' + escapeTipHtml(it.seriesName) + "</span>" +
            '<b style="font-variant-numeric:tabular-nums;">' + escapeTipHtml(formatValue(paramKey, val)) + "</b></div>";
        });
        return html;
      },
    }),
    xAxis: {
      type: "time",
      splitNumber: isCompact ? 4 : 7,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: true, lineStyle: { color: theme.grid } },
      axisLabel: {
        color: theme.muted,
        fontSize: 11,
        fontFamily: CHART_FONT,
        hideOverlap: true,
        formatter: function (val) { return formatEChartsAxisTime(val, labelSpan); },
      },
    },
    yAxis: {
      type: "value",
      scale: true,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { lineStyle: { color: theme.grid } },
      axisLabel: {
        color: theme.muted,
        fontSize: 11,
        fontFamily: CHART_FONT,
        formatter: function (v) { return yTickLabel(v, cfg); },
      },
    },
    series: seriesList,
  }, true);

  instance.resize();
  return instance;
}

export function renderForecastFanChart(el, existingInstance, opts) {
  if (!el || !window.echarts) return existingInstance || null;

  let instance = existingInstance;
  if (!instance) {
    instance = window.echarts.init(el, null, { renderer: "canvas" });
  }

  const { forecast, series, paramKey, mode, spanHours, isDark } = opts;
  const cfg = M4_PARAM[paramKey];
  const horizons = forecast && Array.isArray(forecast.horizons) ? forecast.horizons : [];
  const firstParam = cfg
    ? horizons.map((h) => (h.parameters || []).find((p) => p.parameter === paramKey)).find(Boolean)
    : null;
  if (!cfg || !firstParam) {
    instance.clear();
    return instance;
  }

  const ink = readCssToken("--text", isDark ? "#edf5ef" : "#18221b");
  const muted = readCssToken("--muted", isDark ? "#a3b2a7" : "#4c5b51");
  const gridColor = readCssToken("--line", isDark ? "#29362d" : "#dfe8e1");
  const surface = readCssToken("--card", isDark ? "#1a241c" : "#ffffff");
  const borderStrong = readCssToken("--line-strong", isDark ? "#3a4a40" : "#cbd9cf");
  const accent = readCssToken("--accent", isDark ? "#3f9e67" : "#2f7d4f");
  const warnCol = readCssToken("--seg-warn", isDark ? "#f59e0b" : "#d97706");
  const badCol = readCssToken("--seg-bad", isDark ? "#ef4444" : "#dc2626");
  const histColor = isDark ? "#60a5fa" : "#2563eb";
  const histBand = isDark ? "rgba(96, 165, 250, 0.14)" : "rgba(37, 99, 235, 0.10)";
  const fcBand = isDark ? "rgba(63, 158, 103, 0.20)" : "rgba(47, 125, 79, 0.14)";

  const refMs = Date.parse(forecast.reference_ts);
  const buckets =
    mode === "combined" && series && series.parameter === paramKey && Array.isArray(series.buckets)
      ? series.buckets.filter((b) => isNum(b.mean))
      : [];
  const anomalies = Array.isArray(opts.anomalies)
    ? opts.anomalies.filter((an) => an && String(an.parameter || "").toLowerCase() === String(paramKey || "").toLowerCase())
    : [];

  const histMean = buckets.map((b) => [Date.parse(b.start), Number(b.mean.toFixed(cfg.dec + 1))]);
  const histBase = buckets.map((b) => {
    const low = isNum(b.min) ? b.min : b.mean;
    return [Date.parse(b.start), Number(low.toFixed(cfg.dec + 1))];
  });
  const histSpan = buckets.map((b) => {
    const low = isNum(b.min) ? b.min : b.mean;
    const high = isNum(b.max) ? b.max : b.mean;
    return [Date.parse(b.start), Number(Math.max(0, high - low).toFixed(cfg.dec + 1))];
  });

  const fcPoints = [{
    ts: refMs,
    label: "Saat ini",
    val: firstParam.baseline_value,
    low: firstParam.baseline_value,
    high: firstParam.baseline_value,
    conf: 1.0,
  }];
  horizons.forEach((h) => {
    const p = (h.parameters || []).find((item) => item.parameter === paramKey);
    if (p) {
      fcPoints.push({
        ts: Date.parse(h.target_ts),
        label: "+" + h.horizon_hours + "j",
        val: p.predicted_value,
        low: p.lower_bound,
        high: p.upper_bound,
        conf: h.confidence,
      });
    }
  });

  const fcLine = fcPoints.map((p) => [p.ts, Number(p.val.toFixed(cfg.dec + 1))]);
  const fcLow = fcPoints.map((p) => [p.ts, Number(p.low.toFixed(cfg.dec + 1))]);
  const fcBandHeight = fcPoints.map((p) => [p.ts, Number(Math.max(0, p.high - p.low).toFixed(cfg.dec + 1))]);

  const vals = fcPoints.flatMap((p) => [p.low, p.high, p.val]);
  buckets.forEach((b) => {
    if (isNum(b.min)) vals.push(b.min);
    if (isNum(b.max)) vals.push(b.max);
    if (isNum(b.mean)) vals.push(b.mean);
  });
  if (cfg.warnHigh != null) vals.push(cfg.warnHigh);
  if (cfg.warnLow != null) vals.push(cfg.warnLow);
  if (cfg.badHigh != null && Math.max(...vals) >= cfg.warnHigh - (cfg.max - cfg.min) * 0.15) {
    vals.push(cfg.badHigh);
  }
  const rawMin = Math.min(...vals);
  const rawMax = Math.max(...vals);
  const padSpan = Math.max(rawMax - rawMin, cfg.dec === 2 ? 0.5 : 6);
  const yMin = Number(Math.max(0, rawMin - padSpan * 0.12).toFixed(cfg.dec));
  const yMax = Number((rawMax + padSpan * 0.14).toFixed(cfg.dec));

  const chartSpan = mode === "combined" ? (spanHours || 24) + 24 : 24;
  const markLines = [];
  const addHLine = (yAxis, name, color) => {
    if (yAxis == null || yAxis < yMin || yAxis > yMax) return;
    markLines.push({
      yAxis: yAxis,
      name: name,
      lineStyle: { color: color, type: "dashed", width: 1.25 },
      label: {
        show: true,
        position: "insideStartTop",
        formatter: name + " (" + formatNumber(yAxis, cfg.dec) + ")",
        color: color,
        fontSize: 10,
        fontWeight: 600,
        fontFamily: "Inter, system-ui, sans-serif",
        backgroundColor: surface,
        padding: [1, 4],
        borderRadius: 3,
      },
    });
  };
  addHLine(cfg.warnHigh, "Waspada", warnCol);
  addHLine(cfg.warnLow, "Batas bawah", warnCol);
  addHLine(cfg.badHigh, "Bahaya", badCol);

  if (mode === "combined" && buckets.length && Number.isFinite(refMs)) {
    markLines.push({
      xAxis: refMs,
      name: "Sekarang",
      lineStyle: { color: muted, type: "dashed", width: 1.2 },
      label: {
        show: true,
        position: "insideEndTop",
        formatter: "Sekarang",
        color: muted,
        fontSize: 10,
        fontWeight: 600,
        backgroundColor: surface,
        padding: [1, 5],
        borderRadius: 3,
      },
    });
  }

  const anomalyPoints = anomalies.map((an) => {
    const ts = Date.parse(an.ts);
    if (!Number.isFinite(ts)) return null;
    let yVal = fcLine.length ? fcLine[0][1] : 0;
    if (buckets.length) {
      let best = buckets[0];
      let bestDiff = Math.abs(Date.parse(best.start) - ts);
      for (let i = 1; i < buckets.length; i += 1) {
        const diff = Math.abs(Date.parse(buckets[i].start) - ts);
        if (diff < bestDiff) {
          best = buckets[i];
          bestDiff = diff;
        }
      }
      yVal = best.mean;
    }
    const sev = String(an.severity || "").toLowerCase();
    const pinColor = sev === "critical" || sev === "high" ? badCol : warnCol;
    return {
      name: "Anomali",
      coord: [ts, yVal],
      value: "!",
      itemStyle: { color: pinColor },
      anomalyDesc: an.description || "Anomali terdeteksi",
      anomalySev: sev,
      anomalyTs: an.ts,
    };
  }).filter(Boolean);

  const seriesList = [];
  if (mode === "combined" && buckets.length) {
    seriesList.push(
      {
        name: "_hist_base",
        type: "line",
        stack: "hist-band",
        data: histBase,
        symbol: "none",
        lineStyle: { opacity: 0 },
        silent: true,
        tooltip: { show: false },
      },
      {
        name: "Rentang Min\u2013Maks",
        type: "line",
        stack: "hist-band",
        data: histSpan,
        symbol: "none",
        lineStyle: { opacity: 0 },
        areaStyle: { color: histBand },
        silent: true,
        tooltip: { show: false },
      },
      {
        name: "Historis (Rata-rata)",
        type: "line",
        data: histMean,
        smooth: 0.2,
        showSymbol: buckets.length <= 24,
        symbolSize: 4,
        itemStyle: { color: histColor },
        lineStyle: { color: histColor, width: 2 },
        markPoint: anomalyPoints.length ? {
          symbol: "pin",
          symbolSize: 30,
          label: { color: "#ffffff", fontSize: 10, fontWeight: 700 },
          data: anomalyPoints,
          tooltip: {
            trigger: "item",
            formatter: function (p) {
              const d = p.data || {};
              return "<b>Anomali " + cfg.label + "</b><br/>" +
                formatDateTime(d.anomalyTs) + "<br/>" +
                (d.anomalyDesc || "");
            },
          },
        } : undefined,
      }
    );
  }

  seriesList.push(
    {
      name: "_fc_low",
      type: "line",
      stack: "fc-band",
      data: fcLow,
      symbol: "none",
      lineStyle: { opacity: 0 },
      silent: true,
      tooltip: { show: false },
    },
    {
      name: "Pita Ketidakpastian \u00b1",
      type: "line",
      stack: "fc-band",
      data: fcBandHeight,
      symbol: "none",
      itemStyle: { color: accent },
      lineStyle: { opacity: 0 },
      areaStyle: { color: fcBand },
      silent: true,
      tooltip: { show: false },
    },
    {
      name: "Prakiraan",
      type: "line",
      data: fcLine,
      symbol: "circle",
      symbolSize: 7,
      itemStyle: {
        color: function (params) {
          const val = Array.isArray(params.value) ? params.value[1] : params.value;
          const cls = classifyM4Cell(paramKey, val);
          if (cls === "cell-bad") return badCol;
          if (cls === "cell-warn") return warnCol;
          return accent;
        },
        borderColor: surface,
        borderWidth: 2,
      },
      lineStyle: { color: accent, width: 2.2, type: mode === "combined" ? "dashed" : "solid" },
      markArea: buildAgronomicMarkArea(paramKey, isDark),
      markLine: { silent: true, symbol: "none", data: markLines },
    }
  );

  const histByTs = new Map(buckets.map((b) => [Date.parse(b.start), b]));
  const fcByTs = new Map(fcPoints.map((p) => [p.ts, p]));

  instance.setOption({
    animationDuration: 240,
    backgroundColor: "transparent",
    grid: {
      top: 44,
      right: 18,
      bottom: mode === "combined" && buckets.length ? 54 : 30,
      left: 54,
    },
    legend: {
      top: 0,
      left: 4,
      itemWidth: 14,
      itemHeight: 8,
      textStyle: { color: muted, fontSize: 11, fontFamily: CHART_FONT },
      data: mode === "combined" && buckets.length
        ? ["Historis (Rata-rata)", "Prakiraan", "Pita Ketidakpastian \u00b1"]
        : ["Prakiraan", "Pita Ketidakpastian \u00b1"],
    },
    toolbox: {
      top: -2,
      right: 8,
      feature: {
        saveAsImage: {
          title: "Unduh PNG",
          name: "smart-soil-" + paramKey + "-" + Math.round(spanHours || 24) + "h",
          backgroundColor: surface,
          iconStyle: { borderColor: muted },
        },
      },
    },
    tooltip: {
      trigger: "axis",
      backgroundColor: surface,
      borderColor: borderStrong,
      borderWidth: 1,
      textStyle: { color: ink, fontSize: 12, fontFamily: CHART_FONT },
      axisPointer: { type: "line", lineStyle: { color: muted, type: "dashed", width: 1 } },
      formatter: function (params) {
        if (!params || !params.length) return "";
        const ts = params[0].axisValue;
        const header = '<div style="font-weight:650;margin-bottom:5px;">' +
          escapeTipHtml(formatDateTime(new Date(ts).toISOString())) + "</div>";
        const lines = [];
        const hb = histByTs.get(ts);
        if (hb) {
          const minStr = isNum(hb.min) ? formatNumber(hb.min, cfg.dec) : formatNumber(hb.mean, cfg.dec);
          const maxStr = isNum(hb.max) ? formatNumber(hb.max, cfg.dec) : formatNumber(hb.mean, cfg.dec);
          lines.push(
            '<div style="display:flex;justify-content:space-between;gap:14px;"><span>Historis (rata-rata)</span><strong>' +
              escapeTipHtml(formatValue(paramKey, hb.mean)) + "</strong></div>",
            '<div style="display:flex;justify-content:space-between;gap:14px;color:' + muted + ';"><span>Min \u2013 Maks (' +
              (hb.count || 0) + " sampel)</span><span>" + escapeTipHtml(minStr + "\u2013" + maxStr) + "</span></div>"
          );
        }
        const fp = fcByTs.get(ts);
        if (fp) {
          lines.push(
            '<div style="display:flex;justify-content:space-between;gap:14px;"><span>Prakiraan (' +
              escapeTipHtml(fp.label) + ")</span><strong>" + escapeTipHtml(formatValue(paramKey, fp.val)) + "</strong></div>",
            '<div style="display:flex;justify-content:space-between;gap:14px;color:' + muted + ';"><span>Rentang \u00b1</span><span>' +
              escapeTipHtml(formatNumber(fp.low, cfg.dec) + "\u2013" + formatNumber(fp.high, cfg.dec)) + "</span></div>",
            '<div style="display:flex;justify-content:space-between;gap:14px;color:' + muted + ';"><span>Keyakinan</span><span>' +
              Math.round((fp.conf || 0) * 100) + "%</span></div>"
          );
        }
        return header + lines.join("");
      },
    },
    xAxis: {
      type: "time",
      axisLine: { lineStyle: { color: gridColor } },
      axisTick: { lineStyle: { color: gridColor } },
      splitLine: { show: false },
      axisLabel: {
        color: muted,
        fontSize: 10.5,
        fontFamily: CHART_FONT,
        formatter: function (val) { return formatEChartsAxisTime(val, chartSpan); },
      },
    },
    yAxis: {
      type: "value",
      name: cfg.unit || "",
      nameLocation: "end",
      nameGap: 10,
      nameTextStyle: { color: muted, fontSize: 10.5, fontWeight: 600, fontFamily: CHART_FONT, align: "right" },
      min: yMin,
      max: yMax,
      splitNumber: 4,
      splitLine: { lineStyle: { color: gridColor } },
      axisLabel: {
        color: muted,
        fontSize: 10.5,
        fontFamily: CHART_FONT,
        formatter: function (v) { return formatNumber(Number(v), cfg.dec); },
      },
    },
    dataZoom: mode === "combined" && buckets.length
      ? [
          { type: "inside", xAxisIndex: 0 },
          {
            type: "slider",
            xAxisIndex: 0,
            height: 18,
            bottom: 6,
            borderColor: gridColor,
            fillerColor: isDark ? "rgba(63,158,103,0.16)" : "rgba(47,125,79,0.12)",
            handleStyle: { color: accent, borderColor: accent },
            textStyle: { color: muted, fontSize: 10, fontFamily: CHART_FONT },
          },
        ]
      : [],
    series: seriesList,
  }, true);

  return instance;
}

export function renderSummaryMiniChart(el, existingInstance, opts) {
  if (!el || !window.echarts) return existingInstance || null;
  let instance = existingInstance;
  if (!instance) {
    instance = window.echarts.init(el, null, { renderer: "canvas" });
  }
  const { buckets, paramKey, spanHours, isDark } = opts;
  const cfg = PARAM[paramKey];
  const valid = Array.isArray(buckets) ? buckets.filter((b) => isNum(b.mean)) : [];
  if (!cfg || !valid.length) {
    instance.clear();
    return instance;
  }

  const theme = getChartTheme(isDark);
  const labelSpan = actualSpanHours(valid.map((b) => b.start), spanHours || 24);
  const lineData = valid.map((b) => [Date.parse(b.start), Number(b.mean.toFixed(cfg.dec + 1))]);

  instance.setOption({
    animationDuration: 200,
    backgroundColor: "transparent",
    grid: { top: 14, right: 10, bottom: 24, left: 46 },
    tooltip: Object.assign(sharedTooltipStyle(theme), {
      formatter: function (params) {
        const items = Array.isArray(params) ? params : [params];
        if (!items.length) return "";
        const ts = Array.isArray(items[0].value) ? items[0].value[0] : items[0].axisValue;
        const val = Array.isArray(items[0].value) ? items[0].value[1] : items[0].value;
        return '<div style="font-weight:650;margin-bottom:3px;">' +
          escapeTipHtml(formatDateTime(new Date(ts).toISOString())) + "</div>" +
          "<div>" + escapeTipHtml(cfg.label) + ": <b>" + escapeTipHtml(formatValue(paramKey, val)) + "</b></div>";
      },
    }),
    xAxis: {
      type: "time",
      splitNumber: 4,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: false },
      axisLabel: {
        color: theme.muted,
        fontSize: 10,
        fontFamily: CHART_FONT,
        hideOverlap: true,
        formatter: function (val) { return formatEChartsAxisTime(val, labelSpan); },
      },
    },
    yAxis: {
      type: "value",
      scale: true,
      splitNumber: 3,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { lineStyle: { color: theme.grid } },
      axisLabel: {
        color: theme.muted,
        fontSize: 10,
        fontFamily: CHART_FONT,
        formatter: function (v) { return formatNumber(Number(v), cfg.dec); },
      },
    },
    series: [{
      name: cfg.label,
      type: "line",
      data: lineData,
      smooth: 0.25,
      showSymbol: valid.length <= 16,
      symbolSize: 5,
      itemStyle: { color: cfg.color },
      lineStyle: { color: cfg.color, width: 2.2 },
      markArea: buildAgronomicMarkArea(paramKey, isDark),
    }],
  }, true);

  instance.resize();
  return instance;
}

export function renderSmallMultipleChart(el, existingInstance, opts) {
  if (!el || !window.echarts) return existingInstance || null;
  let instance = existingInstance;
  if (!instance) {
    instance = window.echarts.init(el, null, { renderer: "canvas" });
  }
  const { forecast, series, paramKey, spanHours, isDark, syncGroup } = opts;
  const cfg = M4_PARAM[paramKey] || PARAM[paramKey];
  if (!cfg) {
    instance.clear();
    return instance;
  }

  const theme = getChartTheme(isDark);
  const buckets = series && Array.isArray(series.buckets)
    ? series.buckets.filter((b) => isNum(b.mean)) : [];
  const horizons = forecast && Array.isArray(forecast.horizons) ? forecast.horizons : [];
  const firstParam = horizons.map((h) => (h.parameters || []).find((p) => p.parameter === paramKey)).find(Boolean);

  const histLine = buckets.map((b) => [Date.parse(b.start), Number(b.mean.toFixed(cfg.dec + 1))]);
  const fcLine = [];
  if (firstParam && forecast && forecast.reference_ts) {
    const refMs = Date.parse(forecast.reference_ts);
    fcLine.push([refMs, Number(firstParam.baseline_value.toFixed(cfg.dec + 1))]);
    horizons.forEach((h) => {
      const p = (h.parameters || []).find((item) => item.parameter === paramKey);
      if (p) fcLine.push([Date.parse(h.target_ts), Number(p.predicted_value.toFixed(cfg.dec + 1))]);
    });
  }

  if (!histLine.length && !fcLine.length) {
    instance.clear();
    return instance;
  }

  const allTs = histLine.map((p) => p[0]).concat(fcLine.map((p) => p[0]));
  const span = allTs.length >= 2
    ? Math.max(1, (Math.max.apply(null, allTs) - Math.min.apply(null, allTs)) / 3600000)
    : (spanHours || 24);
  const histColor = isDark ? "#60a5fa" : "#2563eb";
  const seriesList = [];
  if (histLine.length) {
    seriesList.push({
      name: "Historis",
      type: "line",
      data: histLine,
      smooth: 0.22,
      showSymbol: histLine.length <= 16,
      symbolSize: 4,
      itemStyle: { color: histColor },
      lineStyle: { color: histColor, width: 2 },
      markArea: buildAgronomicMarkArea(paramKey, isDark),
    });
  }
  if (fcLine.length) {
    seriesList.push({
      name: "Prakiraan",
      type: "line",
      data: fcLine,
      symbol: "circle",
      symbolSize: 5,
      itemStyle: { color: theme.accent, borderColor: theme.surface, borderWidth: 1.5 },
      lineStyle: { color: theme.accent, width: 2, type: "dashed" },
      markArea: !histLine.length ? buildAgronomicMarkArea(paramKey, isDark) : undefined,
    });
  }

  instance.setOption({
    animationDuration: 180,
    backgroundColor: "transparent",
    grid: { top: 24, right: 12, bottom: 24, left: 48 },
    tooltip: Object.assign(sharedTooltipStyle(theme), {
      formatter: function (params) {
        const items = Array.isArray(params) ? params : [params];
        if (!items.length) return "";
        const ts = Array.isArray(items[0].value) ? items[0].value[0] : items[0].axisValue;
        let html = '<div style="font-weight:650;margin-bottom:4px;">' +
          escapeTipHtml(formatDateTime(new Date(ts).toISOString())) + "</div>";
        items.forEach(function (it) {
          const val = Array.isArray(it.value) ? it.value[1] : it.value;
          if (!isNum(val)) return;
          html += '<div style="display:flex;justify-content:space-between;gap:12px;">' +
            "<span>" + escapeTipHtml(it.seriesName) + "</span><b>" +
            escapeTipHtml(formatValue(paramKey, val)) + "</b></div>";
        });
        return html;
      },
    }),
    xAxis: {
      type: "time",
      splitNumber: 4,
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { show: false },
      axisLabel: {
        color: theme.muted,
        fontSize: 10,
        fontFamily: CHART_FONT,
        hideOverlap: true,
        formatter: function (val) { return formatEChartsAxisTime(val, span); },
      },
    },
    yAxis: {
      type: "value",
      scale: true,
      splitNumber: 3,
      name: cfg.unit || "",
      nameGap: 6,
      nameTextStyle: { color: theme.muted, fontSize: 10, fontFamily: CHART_FONT },
      axisLine: { show: false },
      axisTick: { show: false },
      splitLine: { lineStyle: { color: theme.grid } },
      axisLabel: {
        color: theme.muted,
        fontSize: 10,
        fontFamily: CHART_FONT,
        formatter: function (v) { return formatNumber(Number(v), cfg.dec); },
      },
    },
    series: seriesList,
  }, true);

  if (syncGroup) {
    instance.group = syncGroup;
    window.echarts.connect(syncGroup);
  }
  instance.resize();
  return instance;
}
