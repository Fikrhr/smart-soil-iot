#!/usr/bin/env python3
"""Pembuat fixture time-series historis M4 (deterministik, seed tetap).

Setiap skenario = 24 jam, 1 sampel per 10 menit (144 sampel), dengan pola harian
(suhu naik siang hari, kelembapan turun siang hari), perubahan bertahap, dan
noise sensor kecil. Kolom: moisture_pct, temperature_c, ph, ec_ms_cm.

Jalankan dari root repo:
    python3 crates/m4_analytics/tests/fixtures/generate_fixtures.py
"""
import json
import math
import pathlib
import random

INTERVAL_MIN = 10
HOURS = 24
N = HOURS * 60 // INTERVAL_MIN
OUT = pathlib.Path(__file__).resolve().parent


def lerp(a, b, x):
    return a + (b - a) * x


def smooth(x):
    x = max(0.0, min(1.0, x))
    return x * x * (3 - 2 * x)


def daily(h, amp, peak=14.0):
    return amp * math.cos(2 * math.pi * (h - peak) / 24.0)


def normal(h, g):
    m = 60.0 - daily(h, 1.5) + g(0.4)
    t = 26.5 + daily(h, 3.0) + g(0.15)
    ph = 4.0 + 0.05 * math.sin(2 * math.pi * h / 24.0) + g(0.03)
    ec = 0.50 + g(0.02)
    return m, t, ph, ec


def waterlogging(h, g):
    m = 62.0 if h < 1.0 else lerp(62.0, 94.5, smooth((h - 1.0) / 3.0))
    if h > 21.0:
        m -= 0.4 * (h - 21.0)
    m += -daily(h, 0.5) + g(0.4)
    t = 25.5 + daily(h, 1.5) + g(0.15)
    ph = 4.0 + 0.2 * smooth((h - 1.0) / 6.0) + g(0.03)
    ec = lerp(0.50, 0.40, smooth((h - 1.0) / 6.0)) + g(0.02)
    return m, t, ph, ec


def drought(h, g):
    m = lerp(50.0, 22.0, smooth(h / 10.0)) - daily(h, 1.0) + g(0.4)
    t = 28.5 + daily(h, 4.0) + g(0.2)
    ph = 3.95 + g(0.03)
    ec = lerp(0.50, 0.90, smooth(h / 10.0)) + g(0.02)
    return m, t, ph, ec


def chemical(h, g):
    m = 60.0 - daily(h, 1.0) + g(0.4)
    t = 26.5 + daily(h, 3.0) + g(0.15)
    if h < 2.0:
        ph = 4.0 + g(0.03)
        ec = 0.50 + g(0.02)
    else:
        ph = 2.7 + g(0.04)
        ec = lerp(0.50, 3.5, smooth((h - 2.0) / 2.0)) + g(0.05)
    return m, t, ph, ec


SCENARIOS = [
    ("normal_peat.json", "Skenario Normal",
     "Gambut stabil: kelembapan sekitar 60 persen, pH sekitar 4.0, EC rendah.", 11, normal),
    ("critical_waterlogging.json", "Skenario Kritis Kelembapan: genangan",
     "Hujan lebat mulai jam ke-1, kelembapan naik ke sekitar 94 persen dan bertahan.", 22, waterlogging),
    ("critical_drought.json", "Skenario Kritis Kelembapan: kekeringan",
     "Kelembapan turun bertahap dari 50 ke 22 persen dalam 10 jam lalu bertahan rendah.", 33, drought),
    ("chemical_anomaly.json", "Skenario Anomali Kimiawi",
     "Acid shock jam ke-2 (pH 4.0 ke 2.7 dalam satu langkah) disusul salinitas tinggi (EC naik ke 3.5).", 44, chemical),
]


def write(path, name, description, rows):
    with open(path, "w", encoding="utf-8") as f:
        f.write("{\n")
        f.write('  "name": %s,\n' % json.dumps(name, ensure_ascii=False))
        f.write('  "description": %s,\n' % json.dumps(description, ensure_ascii=False))
        f.write('  "interval_minutes": %d,\n' % INTERVAL_MIN)
        f.write('  "columns": ["moisture_pct", "temperature_c", "ph", "ec_ms_cm"],\n')
        f.write('  "rows": [\n')
        f.write(",\n".join("    " + json.dumps(r) for r in rows))
        f.write("\n  ]\n}\n")


for filename, name, description, seed, fn in SCENARIOS:
    rng = random.Random(seed)
    g = lambda sigma: rng.gauss(0.0, sigma)
    rows = []
    for i in range(N):
        h = i * INTERVAL_MIN / 60.0
        m, t, ph, ec = fn(h, g)
        rows.append([
            round(min(100.0, max(0.0, m)), 2),
            round(t, 2),
            round(max(0.0, ph), 2),
            round(max(0.0, ec), 3),
        ])
    write(OUT / filename, name, description, rows)
    mean = lambda k: sum(r[k] for r in rows) / len(rows)
    print("%-28s n=%d  mean: moisture=%.1f  ph=%.2f  ec=%.2f"
          % (filename, len(rows), mean(0), mean(2), mean(3)))
