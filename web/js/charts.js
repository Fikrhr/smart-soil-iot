/* Modul grafik Chart.js (Riwayat & Perbandingan) dan Apache ECharts 5 (Prakiraan Multi-Horizon M4). */

import { M4_PARAM, PARAM } from "./constants.js";
import {
  axisLabel,
  classifyM4Cell,
  formatDateTime,
  formatEChartsAxisTime,
  formatNumber,
  formatValue,
  isNum,
} from "./pure.js";

export function getChartTheme(isDark) {
  return {
    grid: isDark ? "rgba(255, 255, 255, 0.10)" : "rgba(24, 34, 27, 0.09)",
    text: isDark ? "#a3b2a7" : "#4c5b51",
    warnLine: isDark ? "rgba(251, 191, 36, 0.68)" : "rgba(217, 119, 6, 0.65)",
    badLine: isDark ? "rgba(248, 113, 113, 0.72)" : "rgba(220, 38, 38, 0.68)",
  };
}

function buildThresholds(paramKey) {
  const cfg = PARAM[paramKey];
  if (!cfg) return [];
  const items = [];
  if (cfg.lowWarn != null) items.push({ value: cfg.lowWarn, kind: "warn", label: "Waspada " + formatNumber(cfg.lowWarn, cfg.dec) });
  if (cfg.highWarn != null) items.push({ value: cfg.highWarn, kind: "warn", label: "Waspada " + formatNumber(cfg.highWarn, cfg.dec) });
  if (cfg.lowBad != null) items.push({ value: cfg.lowBad, kind: "bad", label: "Bahaya " + formatNumber(cfg.lowBad, cfg.dec) });
  if (cfg.highBad != null) items.push({ value: cfg.highBad, kind: "bad", label: "Bahaya " + formatNumber(cfg.highBad, cfg.dec) });
  return items;
}

function createThresholdPlugin(paramKey, theme) {
  const thresholds = buildThresholds(paramKey);
  return {
    id: "soilThresholds",
    beforeDatasetsDraw: function (chart) {
      if (!thresholds.length) return;
      const yScale = chart.scales && chart.scales.y;
      const area = chart.chartArea;
      if (!yScale || !area) return;
      const ctx = chart.ctx;
      ctx.save();
      ctx.font = '600 10.5px "Inter", system-ui, sans-serif';
      ctx.textAlign = "right";
      ctx.textBaseline = "bottom";
      thresholds.forEach(function (t) {
        if (t.value < yScale.min || t.value > yScale.max) return;
        const y = yScale.getPixelForValue(t.value);
        if (!Number.isFinite(y) || y < area.top || y > area.bottom) return;
        const color = t.kind === "bad" ? theme.badLine : theme.warnLine;
        ctx.strokeStyle = color;
        ctx.fillStyle = color;
        ctx.lineWidth = 1.25;
        ctx.setLineDash([5, 4]);
        ctx.beginPath();
        ctx.moveTo(area.left, y);
        ctx.lineTo(area.right, y);
        ctx.stroke();
        ctx.setLineDash([]);
        if (y - 14 >= area.top) {
          ctx.fillText(t.label, area.right - 4, y - 2);
        }
      });
      ctx.restore();
    },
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

export function createHistoryChart(canvas, opts) {
  const { buckets, paramKey, spanHours, isDark } = opts;
  const cfg = PARAM[paramKey];
  const theme = getChartTheme(isDark);
  const isCompact = (canvas.parentElement ? canvas.parentElement.clientWidth : window.innerWidth) < 520;
  const labelSpan = actualSpanHours(buckets.map((b) => b.start), spanHours);
  const labels = buckets.map((bucket) => axisLabel(bucket.start, labelSpan, isCompact));
  const values = buckets.map((bucket) => (isNum(bucket.mean) ? bucket.mean : null));
  const thresholdPlugin = createThresholdPlugin(paramKey, theme);

  return new window.Chart(canvas.getContext("2d"), {
    type: "line",
    plugins: [thresholdPlugin],
    data: {
      labels: labels,
      datasets: [{
        label: cfg.label,
        data: values,
        borderColor: cfg.color,
        backgroundColor: cfg.color,
        borderWidth: 2.5,
        pointRadius: buckets.length > 60 ? 0 : 2.5,
        pointHoverRadius: 4,
        tension: 0.25,
        spanGaps: true,
        fill: false,
      }],
    },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      animation: false,
      layout: { padding: { left: 4, right: 8, top: 4, bottom: 4 } },
      interaction: { mode: "index", intersect: false },
      plugins: {
        legend: { display: false },
        tooltip: {
          callbacks: {
            title: function (items) {
              const idx = items && items.length ? items[0].dataIndex : -1;
              return idx >= 0 && buckets[idx] ? formatDateTime(buckets[idx].start) : "";
            },
            label: function (context) {
              return cfg.label + ": " + formatValue(paramKey, context.parsed.y);
            },
          },
        },
      },
      scales: {
        x: {
          grid: { color: theme.grid, drawTicks: false },
          border: { display: false },
          ticks: {
            color: theme.text,
            maxTicksLimit: isCompact ? 4 : 6,
            autoSkip: true,
            autoSkipPadding: isCompact ? 18 : 14,
            maxRotation: 0,
            padding: 8,
          },
        },
        y: {
          beginAtZero: false,
          grid: { color: theme.grid, drawTicks: false },
          border: { display: false },
          ticks: {
            color: theme.text,
            padding: 8,
            callback: function (value) { return yTickLabel(value, cfg); },
          },
        },
      },
    },
  });
}

export function createCompareChart(canvas, opts) {
  const { devices, compareSeries, paramKey, spanHours, isDark, deviceColor } = opts;

  const timeSet = new Set();
  devices.forEach((device) => {
    const series = compareSeries[device.device_id];
    if (series && Array.isArray(series.buckets)) {
      series.buckets.forEach(function (bucket) { timeSet.add(bucket.start); });
    }
  });
  const times = Array.from(timeSet).sort(function (a, b) { return Date.parse(a) - Date.parse(b); });
  if (!times.length) return null;

  const cfg = PARAM[paramKey];
  const theme = getChartTheme(isDark);
  const isCompact = (canvas.parentElement ? canvas.parentElement.clientWidth : window.innerWidth) < 520;
  const labelSpan = actualSpanHours(times, spanHours);
  const labels = times.map((iso) => axisLabel(iso, labelSpan, isCompact));

  const datasets = devices.map((device) => {
    const series = compareSeries[device.device_id];
    const byStart = {};
    if (series && Array.isArray(series.buckets)) {
      series.buckets.forEach(function (bucket) { byStart[bucket.start] = bucket; });
    }
    const color = deviceColor(device.device_id);
    return {
      label: device.name,
      data: times.map(function (iso) {
        const bucket = byStart[iso];
        return bucket && isNum(bucket.mean) ? bucket.mean : null;
      }),
      borderColor: color,
      backgroundColor: color,
      borderWidth: 2,
      pointRadius: times.length > 60 ? 0 : 2.5,
      pointHoverRadius: 4,
      tension: 0.22,
      spanGaps: true,
      fill: false,
    };
  });

  const hasAny = datasets.some((d) => d.data.some((v) => isNum(v)));
  if (!hasAny) return null;
  const thresholdPlugin = createThresholdPlugin(paramKey, theme);

  return new window.Chart(canvas.getContext("2d"), {
    type: "line",
    plugins: [thresholdPlugin],
    data: { labels: labels, datasets: datasets },
    options: {
      responsive: true,
      maintainAspectRatio: false,
      animation: false,
      layout: { padding: { left: 4, right: 8, top: 4, bottom: 4 } },
      interaction: { mode: "index", intersect: false },
      plugins: {
        legend: {
          display: true,
          position: "top",
          align: "start",
          labels: {
            color: theme.text,
            usePointStyle: true,
            pointStyle: "line",
            boxWidth: 18,
            boxHeight: 8,
            padding: 14,
            font: { size: 12 },
          },
        },
        tooltip: {
          callbacks: {
            title: function (items) {
              const idx = items && items.length ? items[0].dataIndex : -1;
              return idx >= 0 && times[idx] ? formatDateTime(times[idx]) : "";
            },
            label: function (context) {
              return context.dataset.label + ": " + formatValue(paramKey, context.parsed.y);
            },
          },
        },
      },
      scales: {
        x: {
          grid: { color: theme.grid, drawTicks: false },
          border: { display: false },
          ticks: {
            color: theme.text,
            maxTicksLimit: isCompact ? 4 : 7,
            autoSkip: true,
            autoSkipPadding: isCompact ? 18 : 14,
            maxRotation: 0,
            padding: 8,
          },
        },
        y: {
          beginAtZero: false,
          grid: { color: theme.grid, drawTicks: false },
          border: { display: false },
          ticks: {
            color: theme.text,
            padding: 8,
            callback: function (value) { return yTickLabel(value, cfg); },
          },
        },
      },
    },
  });
}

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
      textStyle: { color: muted, fontSize: 11, fontFamily: "Inter, system-ui, sans-serif" },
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
      textStyle: { color: ink, fontSize: 12, fontFamily: "Inter, system-ui, sans-serif" },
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
        fontFamily: "JetBrains Mono, monospace",
        formatter: function (val) { return formatEChartsAxisTime(val, chartSpan); },
      },
    },
    yAxis: {
      type: "value",
      name: cfg.unit || "",
      nameLocation: "end",
      nameGap: 10,
      nameTextStyle: { color: muted, fontSize: 10.5, fontWeight: 600, align: "right" },
      min: yMin,
      max: yMax,
      splitNumber: 4,
      splitLine: { lineStyle: { color: gridColor } },
      axisLabel: {
        color: muted,
        fontSize: 10.5,
        fontFamily: "JetBrains Mono, monospace",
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
            textStyle: { color: muted, fontSize: 10, fontFamily: "JetBrains Mono, monospace" },
          },
        ]
      : [],
    series: seriesList,
  }, true);

  return instance;
}
