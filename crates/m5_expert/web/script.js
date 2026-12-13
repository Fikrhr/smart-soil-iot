// Dashboard pakar M5: tambah tanaman, tambah aturan perlakuan, filter petak per tanaman.
// Vanilla JS murni, tanpa build step, agar bisa dilayani langsung dari axum.

const $ = (sel) => document.querySelector(sel);

function setStatus(el, message, ok) {
  el.textContent = message;
  el.className = "status " + (ok ? "ok" : "err");
}

// Semua teks dari server/pakar dimasukkan lewat textContent (bukan innerHTML),
// supaya isi seperti "<img onerror=...>" tampil sebagai teks dan tidak dijalankan.
function appendRow(tbody, cells) {
  const row = document.createElement("tr");
  for (const cell of cells) {
    const td = document.createElement("td");
    if (cell instanceof Node) {
      td.appendChild(cell);
    } else {
      td.textContent = cell;
    }
    row.appendChild(td);
  }
  tbody.appendChild(row);
}

async function api(path, options) {
  const res = await fetch(path, options);
  const body = await res.json().catch(() => ({}));
  if (!res.ok) {
    throw new Error(body.error || `HTTP ${res.status}`);
  }
  return body;
}

function fillPlantSelect(select, plants, withPlaceholder) {
  const previous = select.value;
  select.innerHTML = "";
  if (withPlaceholder) {
    const opt = document.createElement("option");
    opt.value = "";
    opt.textContent = "(pilih tanaman)";
    select.appendChild(opt);
  }
  for (const plant of plants) {
    const opt = document.createElement("option");
    opt.value = plant.plant_id;
    opt.textContent = `${plant.display_name} (${plant.plant_id})`;
    select.appendChild(opt);
  }
  if (plants.some((p) => p.plant_id === previous)) {
    select.value = previous;
  }
}

async function loadPlants() {
  const plants = await api("/api/v1/plants");

  const tbody = $("#table-plants tbody");
  tbody.innerHTML = "";
  for (const plant of plants) {
    appendRow(tbody, [
      plant.plant_id,
      plant.display_name,
      (plant.applicable_stages || []).join(", ") || "(semua)",
      plant.notes || "",
    ]);
  }

  fillPlantSelect($("#rule-plant-select"), plants, false);
  fillPlantSelect($("#assign-plant-select"), plants, false);
  fillPlantSelect($("#rules-plant-filter"), plants, true);
  fillPlantSelect($("#filter-plant-select"), plants, true);

  return plants;
}

async function loadRulesFor(plantId) {
  const tbody = $("#table-rules tbody");
  tbody.innerHTML = "";
  if (!plantId) return;

  const rules = await api(`/api/v1/rules?plant_id=${encodeURIComponent(plantId)}`);
  for (const rule of rules) {
    const edit = document.createElement("button");
    edit.type = "button";
    edit.className = "btn btn-small";
    edit.textContent = "Ubah";
    edit.addEventListener("click", () => fillRuleForm(rule));
    appendRow(tbody, [
      rule.rule_id,
      rule.version,
      rule.stage || "(semua)",
      `${rule.condition.risk_kind} \u2265 ${rule.condition.min_level}`,
      rule.action,
      rule.priority,
      edit,
    ]);
  }
}

// Mengisi form aturan dari aturan tersimpan; menyimpannya lagi (dengan id yang sama)
// membuat versi baru, jadi pakar tidak perlu mengetik ulang semuanya.
function fillRuleForm(rule) {
  const f = $("#form-rule").elements; // bukan form.action: input "action" membayangi properti form
  f.plant_id.value = rule.plant_id;
  f.risk_kind.value = rule.condition.risk_kind;
  f.min_level.value = rule.condition.min_level;
  f.action.value = rule.action;
  f.priority.value = rule.priority;
  f.stage.value = rule.stage || "";
  f.rationale.value = rule.rationale || "";
  f.rule_id.value = rule.rule_id;
  $("#rule-advanced").open = true;
  setStatus(
    $("#status-rule"),
    `Mengubah ${rule.rule_id} (${rule.version}); simpan untuk membuat versi baru.`,
    true
  );
  f.action.focus();
}

async function loadPlotsFor(plantId) {
  const list = $("#list-plots");
  list.innerHTML = "";
  if (!plantId) return;

  const plots = await api(`/api/v1/plots?plant_id=${encodeURIComponent(plantId)}`);
  if (plots.length === 0) {
    const li = document.createElement("li");
    li.textContent = "Belum ada petak yang menanam tanaman ini.";
    list.appendChild(li);
    return;
  }
  for (const plotId of plots) {
    const li = document.createElement("li");
    li.textContent = plotId;
    list.appendChild(li);
  }
}

function setupPlantForm() {
  $("#form-plant").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const data = new FormData(form);
    const stages = Array.from(form.applicable_stages.selectedOptions).map((o) => o.value);

    try {
      await api("/api/v1/plants", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          plant_id: data.get("plant_id") || null,
          display_name: data.get("display_name"),
          applicable_stages: stages,
          notes: data.get("notes") || null,
        }),
      });
      setStatus($("#status-plant"), "Tanaman ditambahkan.", true);
      form.reset();
      await loadPlants();
    } catch (err) {
      setStatus($("#status-plant"), err.message, false);
    }
  });
}

function setupRuleForm() {
  $("#form-rule").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const data = new FormData(form);
    const stage = data.get("stage");

    try {
      const saved = await api("/api/v1/rules", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          rule_id: data.get("rule_id") || null,
          plant_id: data.get("plant_id"),
          stage: stage || null,
          risk_kind: data.get("risk_kind"),
          min_level: data.get("min_level"),
          action: data.get("action"),
          priority: data.get("priority"),
          rationale: data.get("rationale") || null,
        }),
      });
      setStatus(
        $("#status-rule"),
        `Aturan ${saved.rule_id} tersimpan sebagai ${saved.version}.`,
        true
      );
      form.reset();
      form.elements.plant_id.value = saved.plant_id; // lanjut menambah aturan untuk tanaman yang sama
      $("#rules-plant-filter").value = saved.plant_id;
      await loadRulesFor(saved.plant_id);
    } catch (err) {
      setStatus($("#status-rule"), err.message, false);
    }
  });

  $("#rules-plant-filter").addEventListener("change", (ev) => {
    loadRulesFor(ev.target.value);
  });
}

function setupAssignForm() {
  $("#form-assign").addEventListener("submit", async (ev) => {
    ev.preventDefault();
    const form = ev.target;
    const data = new FormData(form);

    try {
      const assignment = await api("/api/v1/plots", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          plot_id: data.get("plot_id") || null,
          plant_id: data.get("plant_id"),
        }),
      });
      setStatus(
        $("#status-assign"),
        `Petak ${assignment.plot_id} ditandai menanam ${assignment.plant_id}.`,
        true
      );
      form.reset();
      $("#filter-plant-select").value = assignment.plant_id;
      await loadPlotsFor(assignment.plant_id);
    } catch (err) {
      setStatus($("#status-assign"), err.message, false);
    }
  });

  $("#filter-plant-select").addEventListener("change", (ev) => {
    loadPlotsFor(ev.target.value);
  });
}


// ---- Tanaman & rekomendasi (butuh soil_server: M3 + M4 + M5) ----

const RISK_LABEL = {
  waterlogging: "Waterlogging",
  dryness: "Kekeringan",
  ph_shift: "Pergeseran pH",
  ec_anomaly: "Anomali EC",
};
const LEVEL_TAG = { low: "ok", medium: "warn", high: "bad", critical: "bad" };
const PRIORITY_TAG = { low: "ok", normal: "warn", urgent: "bad" };

// Semua teks lewat textContent (tidak ada innerHTML) agar isi dari server tampil apa adanya.
function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined && text !== null) node.textContent = text;
  return node;
}

function metaRow(label, value) {
  const row = el("div", "meta-row");
  row.appendChild(el("dt", null, label));
  const dd = el("dd");
  if (value instanceof Node) dd.appendChild(value);
  else dd.textContent = value;
  row.appendChild(dd);
  return row;
}

// Aturan pakar milik tanaman petak ini, dengan penanda apakah aturan itu sedang menyala.
// "Menyala" = aturan itu yang dipakai rekomendasi di atas (dibaca dari fired_rules, bukan
// dihitung ulang di browser).
function renderRulesBox(item, rules) {
  const box = el("div", "rules-box");
  box.appendChild(el("span", "reco-label", `Aturan pakar tanaman ini (${rules.length})`));
  if (rules.length === 0) {
    box.appendChild(el("p", "note", "Belum ada aturan pakar untuk tanaman ini; yang dipakai aturan dasar M5."));
    return box;
  }
  const fired = new Set(((item.recommendation || {}).fired_rules || []).map((r) => r.rule_id));
  const list = el("ul", "rules-list");
  for (const rule of rules) {
    const li = el("li");
    const label = RISK_LABEL[rule.condition.risk_kind] || rule.condition.risk_kind;
    const phase = rule.stage ? ` (fase ${rule.stage})` : "";
    li.appendChild(
      el("span", "rule-text", `${rule.rule_id} ${rule.version}${phase}: ${label} \u2265 ${rule.condition.min_level} \u2192 ${rule.action}`)
    );
    let tag;
    if (fired.has(rule.rule_id)) tag = el("span", "tag ok", "Menyala");
    else if (rule.stage && rule.stage !== item.stage) tag = el("span", "tag", `Fase ${item.stage} tidak cocok`);
    else tag = el("span", "tag", "Belum menyala");
    li.appendChild(tag);
    list.appendChild(li);
  }
  box.appendChild(list);
  return box;
}

function renderPlotCard(item, rules) {
  const card = el("article", "card plot-card");

  const head = el("div", "plot-card-head");
  const title = el("div");
  title.appendChild(el("h3", null, item.plot_name));
  title.appendChild(el("p", "muted small", `Petak ${item.plot_id.slice(0, 8)}`));
  head.appendChild(title);
  if (item.recommendation) {
    const p = item.recommendation.priority;
    head.appendChild(el("span", `tag ${PRIORITY_TAG[p] || ""}`, `Prioritas ${p}`));
  }
  card.appendChild(head);

  const meta = el("dl", "meta-list");
  meta.appendChild(metaRow("Tanaman", item.plant_name || "\u2014"));
  const key = el("code", null, item.plant_id || "\u2014");
  meta.appendChild(metaRow("Kunci aturan", key));
  meta.appendChild(metaRow("Plot / lahan", item.plot_name));
  meta.appendChild(metaRow("Luas lahan", item.area_ha == null ? "\u2014" : `${item.area_ha} ha`));
  meta.appendChild(metaRow("Fase tumbuh", item.stage));
  meta.appendChild(metaRow("Sampel dianalisis", String(item.sample_count)));
  card.appendChild(meta);

  if (item.risks.length > 0) {
    const risks = el("div", "risk-row");
    for (const r of item.risks) {
      const label = RISK_LABEL[r.kind] || r.kind;
      risks.appendChild(el("span", `tag ${LEVEL_TAG[r.level] || ""}`, `${label}: ${r.level}`));
    }
    card.appendChild(risks);
  }

  if (item.recommendation) {
    const rec = item.recommendation;
    const box = el("div", `reco ${rec.priority}`);
    box.appendChild(el("span", "reco-label", "Rekomendasi perlakuan"));
    box.appendChild(el("span", "reco-action", rec.action));
    const lines = el("ul");
    for (const line of rec.explanation) lines.appendChild(el("li", null, line));
    box.appendChild(lines);
    const rules = rec.fired_rules.map((r) => `${r.rule_id} ${r.rule_version}`).join(", ") || "-";
    box.appendChild(
      el(
        "span",
        "reco-foot",
        `Aturan: ${rules} \u00b7 keyakinan ${Math.round(rec.confidence * 100)}% \u00b7 ${rec.provenance.method}`
      )
    );
    card.appendChild(box);
  }

  card.appendChild(renderRulesBox(item, rules || []));

  if (item.message) card.appendChild(el("p", "note", item.message));
  return card;
}

let overviewBusy = false;

// Aturan pakar per kunci tanaman (katalog M5 + tanaman dari petak M3).
async function fetchRulesByPlant(catalog, items) {
  const keys = new Set(catalog.map((p) => p.plant_id));
  for (const item of items) if (item.plant_id) keys.add(item.plant_id);
  const list = Array.from(keys);
  const results = await Promise.all(
    list.map((k) => api(`/api/v1/rules?plant_id=${encodeURIComponent(k)}`).catch(() => []))
  );
  return new Map(list.map((k, i) => [k, results[i]]));
}

// Ringkasan tanaman: katalog M5 + nama tanaman dari petak M3, dengan jumlah petak dan aturan.
function renderPlantSummary(catalog, items, rulesByPlant) {
  const tbody = $("#table-overview-plants tbody");

  const rows = new Map(); // kunci aturan -> {name, key, inCatalog}
  for (const p of catalog) {
    rows.set(p.plant_id, { name: p.display_name, key: p.plant_id, inCatalog: true });
  }
  for (const item of items) {
    if (item.plant_id && !rows.has(item.plant_id)) {
      rows.set(item.plant_id, { name: item.plant_name || item.plant_id, key: item.plant_id, inCatalog: false });
    }
  }

  const fragment = document.createDocumentFragment();
  for (const r of rows.values()) {
    const tr = document.createElement("tr");
    const plots = items.filter((it) => it.plant_id === r.key).length;
    const rules = (rulesByPlant.get(r.key) || []).length;
    const cells = [
      r.inCatalog ? r.name : `${r.name} (belum di katalog M5)`,
      r.key,
      String(plots),
      String(rules),
    ];
    for (const text of cells) {
      const td = document.createElement("td");
      td.textContent = text;
      tr.appendChild(td);
    }
    fragment.appendChild(tr);
  }
  if (rows.size === 0) {
    const tr = document.createElement("tr");
    const td = document.createElement("td");
    td.colSpan = 4;
    td.className = "muted";
    td.textContent = "Belum ada tanaman.";
    tr.appendChild(td);
    fragment.appendChild(tr);
  }
  tbody.replaceChildren(fragment);
}

// `silent`: muat ulang otomatis tanpa mengosongkan kartu atau menampilkan "Memuat...".
async function loadOverview(silent) {
  if (overviewBusy) return;
  overviewBusy = true;
  const grid = $("#overview-grid");
  const state = $("#overview-state");
  const stage = $("#overview-stage").value;
  const hours = $("#overview-hours").value;
  if (silent !== true) {
    grid.textContent = "";
    setStatus(state, "Memuat...", true);
  }

  try {
    const items = await api(`/api/v1/recommendations?stage=${stage}&hours=${hours}`);
    const catalog = await api("/api/v1/plants");
    const rulesByPlant = await fetchRulesByPlant(catalog, items);
    grid.replaceChildren(
      ...items.map((item) => renderPlotCard(item, rulesByPlant.get(item.plant_id) || []))
    );
    renderPlantSummary(catalog, items, rulesByPlant);
    const now = new Date().toLocaleTimeString("id-ID");
    setStatus(
      state,
      items.length === 0
        ? `Belum ada petak terdaftar di M3. Diperbarui ${now}.`
        : `Diperbarui ${now} \u00b7 otomatis tiap 10 detik.`,
      true
    );
  } catch (err) {
    const missing = /HTTP 404/.test(err.message);
    grid.textContent = "";
    setStatus(
      state,
      missing
        ? "Tampilan ini butuh soil_server (jalankan: cargo run -p soil_server). Contoh expert_dashboard tidak punya data petak dari M3."
        : err.message,
      false
    );
  } finally {
    overviewBusy = false;
  }
}

function setupOverview() {
  $("#overview-refresh").addEventListener("click", () => loadOverview());
  $("#overview-stage").addEventListener("change", () => loadOverview());
  $("#overview-hours").addEventListener("change", () => loadOverview());

  // Data sensor terus masuk, dan pakar menambah tanaman/aturan di menu lain: muat ulang
  // otomatis selama halaman ini terbuka dan tab browser terlihat.
  setInterval(() => {
    const open = $("#view-overview").classList.contains("active");
    if (open && !document.hidden) loadOverview(true);
  }, 10000);
}

// Sidebar: tiap tombol membuka satu panel; di layar sempit sidebar menjadi laci.
function setupSidebar() {
  const sidebar = $("#sidebar");
  const backdrop = $("#sidebar-backdrop");
  const toggle = $("#menu-toggle");

  const setOpen = (open) => {
    sidebar.classList.toggle("open", open);
    backdrop.classList.toggle("show", open);
    toggle.setAttribute("aria-expanded", String(open));
  };

  toggle.addEventListener("click", () => setOpen(true));
  $("#sidebar-close").addEventListener("click", () => setOpen(false));
  backdrop.addEventListener("click", () => setOpen(false));
  document.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") setOpen(false);
  });

  const links = document.querySelectorAll(".side-link");
  for (const link of links) {
    link.addEventListener("click", () => {
      for (const l of links) {
        l.classList.remove("active");
        l.setAttribute("aria-selected", "false");
      }
      for (const v of document.querySelectorAll(".view")) v.classList.remove("active");
      link.classList.add("active");
      link.setAttribute("aria-selected", "true");
      document.getElementById(link.dataset.view).classList.add("active");
      $("#page-title").textContent = link.dataset.title;
      setOpen(false);
      // Kembali ke halaman ini = data terbaru (tanaman/aturan/petak baru dari menu lain).
      if (link.dataset.view === "view-overview") loadOverview(true);
    });
  }
}

async function main() {
  setupSidebar();
  setupOverview();
  setupPlantForm();
  setupRuleForm();
  setupAssignForm();
  await loadPlants();
  await loadOverview();
}

main();
