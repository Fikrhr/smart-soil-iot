CREATE TABLE IF NOT EXISTS readings (
    device_id    TEXT    NOT NULL,
    plot_id      TEXT    NOT NULL,
    ts_ms        INTEGER NOT NULL,
    moisture     REAL    NOT NULL,
    temperature  REAL    NOT NULL,
    ph           REAL    NOT NULL,
    ec           REAL    NOT NULL,
    quality      TEXT    NOT NULL,
    npk_pct      REAL    NOT NULL DEFAULT 0.0,
    npk_category TEXT    NOT NULL DEFAULT 'ideal',
    PRIMARY KEY (device_id, ts_ms)
);
CREATE INDEX IF NOT EXISTS idx_readings_plot_ts ON readings (plot_id, ts_ms);

CREATE TABLE IF NOT EXISTS alerts (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    plot_id    TEXT    NOT NULL,
    ts_ms      INTEGER NOT NULL,
    level      TEXT    NOT NULL,
    message    TEXT    NOT NULL,
    provenance TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_alerts_plot_ts ON alerts (plot_id, ts_ms);

CREATE TABLE IF NOT EXISTS plots (
    plot_id   TEXT PRIMARY KEY,
    name      TEXT NOT NULL,
    area_ha   REAL,
    plant     TEXT
);

CREATE TABLE IF NOT EXISTS devices (
    device_id   TEXT PRIMARY KEY,
    external_id TEXT UNIQUE,
    name        TEXT NOT NULL,
    region      TEXT,
    plot_id     TEXT,
    plant       TEXT
);

CREATE TABLE IF NOT EXISTS plot_aliases (
    external_id TEXT PRIMARY KEY,
    plot_id     TEXT NOT NULL
);