/* State, computed, dan aksi untuk tab Sistem Pakar (Modul 5). */

import { EXPERT_PRIORITY, EXPERT_SUB_TABS, GROWTH_STAGES } from "./constants.js";
import { fetchJson, postJson } from "./api.js";
import { formatPlantLabel } from "./pure.js";

export function createExpertData() {
  return {
    expertSubTab: "overview",
    expertUnavailable: false,
    expertBusy: false,
    expertStage: "vegetative",
    expertHours: 24,
    expertPlants: [],
    expertRecommendations: [],
    expertRulesByPlant: {},
    expertOverviewError: "",
    expertPlantForm: { display_name: "", plant_id: "", applicable_stages: [], notes: "" },
    expertPlantStatus: "",
    expertPlantStatusType: "ok",
    expertRuleForm: {
      rule_id: "",
      plant_id: "",
      risk_kind: "waterlogging",
      min_level: "high",
      priority: "normal",
      action: "",
      stage: "",
      rationale: "",
    },
    expertRuleAdvOpen: false,
    expertRuleStatus: "",
    expertRuleStatusType: "ok",
    expertRulesFilter: "",
    expertAssignForm: { plant_id: "", plot_id: "" },
    expertAssignStatus: "",
    expertAssignStatusType: "ok",
    expertPlotsFilter: "",
    expertFilteredPlots: [],
    growthStages: GROWTH_STAGES,
    expertSubTabs: EXPERT_SUB_TABS,
  };
}

export const expertComputed = {
  expertPlantSummary: function () {
    const rows = {};
    const order = [];
    const rulesMap = this.expertRulesByPlant || {};
    const items = this.expertRecommendations || [];
    (this.expertPlants || []).forEach(function (p) {
      rows[p.plant_id] = { key: p.plant_id, name: p.display_name, inCatalog: true };
      order.push(p.plant_id);
    });
    items.forEach(function (item) {
      if (item.plant_id && !rows[item.plant_id]) {
        rows[item.plant_id] = {
          key: item.plant_id,
          name: formatPlantLabel(item.plant_name || item.plant_id),
          inCatalog: false,
        };
        order.push(item.plant_id);
      }
    });
    return order.map(function (key) {
      const entry = rows[key];
      return {
        key: entry.key,
        name: entry.name,
        inCatalog: entry.inCatalog,
        plotCount: items.filter(function (it) { return it.plant_id === key; }).length,
        ruleCount: (rulesMap[key] || []).length,
      };
    });
  },
  expertCurrentRules: function () {
    if (!this.expertRulesFilter) return [];
    return (this.expertRulesByPlant && this.expertRulesByPlant[this.expertRulesFilter]) || [];
  },
};

export const expertMethods = {
  setExpertSubTab: function (key) {
    this.expertSubTab = key;
    if (key === "overview") this.loadExpertOverview(true);
    if (key === "rules" && this.expertRulesFilter) this.loadExpertRules(this.expertRulesFilter);
    if (key === "plots" && this.expertPlotsFilter) this.loadExpertPlots(this.expertPlotsFilter);
  },
  growthStageLabel: function (key) {
    const found = GROWTH_STAGES.find(function (s) { return s.key === key; });
    return found ? found.label : String(key || "\u2014");
  },
  expertPriorityMeta: function (priority) {
    const key = String(priority || "normal").toLowerCase();
    return EXPERT_PRIORITY[key] || { cls: "info", text: String(priority || "Normal") };
  },
  formatFiredRules: function (fired) {
    if (!Array.isArray(fired) || !fired.length) return "aturan dasar";
    return fired.map(function (r) { return r.rule_id + " " + r.rule_version; }).join(", ");
  },
  rulesForPlant: function (plantId) {
    if (!plantId) return [];
    return (this.expertRulesByPlant && this.expertRulesByPlant[plantId]) || [];
  },
  expertRuleBadge: function (item, rule) {
    const fired = (item && item.recommendation && Array.isArray(item.recommendation.fired_rules))
      ? item.recommendation.fired_rules : [];
    if (fired.some(function (r) { return r.rule_id === rule.rule_id; })) {
      return { cls: "ok", text: "Menyala" };
    }
    if (rule.stage && rule.stage !== item.stage) {
      return { cls: "none", text: "Fase " + this.growthStageLabel(item.stage) + " tidak cocok" };
    }
    return { cls: "none", text: "Belum menyala" };
  },
  loadExpertPlants: async function () {
    const plants = await fetchJson("/expert/api/v1/plants", false, this.authToken);
    this.expertPlants = Array.isArray(plants) ? plants : [];
    if (this.expertPlants.length) {
      const firstId = this.expertPlants[0].plant_id;
      if (!this.expertRuleForm.plant_id) this.expertRuleForm.plant_id = firstId;
      if (!this.expertAssignForm.plant_id) this.expertAssignForm.plant_id = firstId;
      if (!this.expertRulesFilter) this.expertRulesFilter = firstId;
      if (!this.expertPlotsFilter) this.expertPlotsFilter = firstId;
    }
    return this.expertPlants;
  },
  loadExpertRules: async function (plantId) {
    if (!plantId) return [];
    const list = await fetchJson("/expert/api/v1/rules?plant_id=" + encodeURIComponent(plantId), false, this.authToken);
    this.expertRulesByPlant = Object.assign({}, this.expertRulesByPlant, {
      [plantId]: Array.isArray(list) ? list : [],
    });
    return this.expertRulesByPlant[plantId];
  },
  loadExpertPlots: async function (plantId) {
    if (!plantId) {
      this.expertFilteredPlots = [];
      return [];
    }
    const list = await fetchJson("/expert/api/v1/plots?plant_id=" + encodeURIComponent(plantId), false, this.authToken);
    this.expertFilteredPlots = Array.isArray(list) ? list : [];
    return this.expertFilteredPlots;
  },
  loadExpertOverview: async function (silent) {
    if (!silent) {
      this.expertBusy = true;
      this.expertOverviewError = "";
    }
    try {
      const qs = "?stage=" + encodeURIComponent(this.expertStage) + "&hours=" + encodeURIComponent(this.expertHours);
      const results = await Promise.all([
        fetchJson("/expert/api/v1/recommendations" + qs, false, this.authToken),
        this.loadExpertPlants(),
      ]);
      const items = Array.isArray(results[0]) ? results[0] : [];
      this.expertRecommendations = items;
      this.expertUnavailable = false;
      const keySet = new Set(this.expertPlants.map(function (p) { return p.plant_id; }));
      items.forEach(function (it) { if (it.plant_id) keySet.add(it.plant_id); });
      const keys = Array.from(keySet);
      const ruleLists = await Promise.all(
        keys.map((k) => fetchJson("/expert/api/v1/rules?plant_id=" + encodeURIComponent(k), true, this.authToken).catch(function () { return []; }))
      );
      const nextMap = {};
      keys.forEach(function (k, idx) { nextMap[k] = Array.isArray(ruleLists[idx]) ? ruleLists[idx] : []; });
      this.expertRulesByPlant = nextMap;
    } catch (err) {
      if (err && err.status === 404) {
        this.expertUnavailable = true;
      } else if (!silent) {
        this.expertOverviewError = (err && (err.userMessage || err.message)) || "Gagal memuat rekomendasi sistem pakar.";
      }
    } finally {
      if (!silent) this.expertBusy = false;
    }
  },
  loadExpertAll: async function () {
    this.expertUnavailable = false;
    await this.loadExpertOverview(false);
    if (!this.expertUnavailable && this.expertPlotsFilter) {
      this.loadExpertPlots(this.expertPlotsFilter).catch(function () {});
    }
  },
  submitExpertPlant: async function () {
    this.expertBusy = true;
    this.expertPlantStatus = "";
    try {
      const f = this.expertPlantForm;
      const res = await postJson("/expert/api/v1/plants", {
        plant_id: (f.plant_id || "").trim() || null,
        display_name: f.display_name,
        applicable_stages: f.applicable_stages.slice(),
        notes: (f.notes || "").trim() || null,
      }, this.authToken);
      if (!res.ok) {
        this.expertPlantStatus = (res.body && res.body.error) || "Gagal menambahkan tanaman.";
        this.expertPlantStatusType = "error";
        return;
      }
      this.expertPlantStatus = "Tanaman " + res.body.display_name + " (" + res.body.plant_id + ") berhasil ditambahkan.";
      this.expertPlantStatusType = "ok";
      this.expertPlantForm = { display_name: "", plant_id: "", applicable_stages: [], notes: "" };
      await this.loadExpertOverview(true);
    } catch (_) {
      this.expertPlantStatus = "Gagal terhubung ke layanan sistem pakar.";
      this.expertPlantStatusType = "error";
    } finally {
      this.expertBusy = false;
    }
  },
  editExpertRule: function (rule) {
    this.expertRuleForm = {
      rule_id: rule.rule_id,
      plant_id: rule.plant_id,
      risk_kind: rule.condition.risk_kind,
      min_level: rule.condition.min_level,
      priority: rule.priority,
      action: rule.action,
      stage: rule.stage || "",
      rationale: rule.rationale || "",
    };
    this.expertRuleAdvOpen = true;
    this.expertRuleStatus = "Mengubah " + rule.rule_id + " (" + rule.version + "); simpan untuk membuat versi baru.";
    this.expertRuleStatusType = "info";
  },
  resetExpertRuleForm: function () {
    const plantId = this.expertRuleForm.plant_id || (this.expertPlants[0] ? this.expertPlants[0].plant_id : "");
    this.expertRuleForm = {
      rule_id: "",
      plant_id: plantId,
      risk_kind: "waterlogging",
      min_level: "high",
      priority: "normal",
      action: "",
      stage: "",
      rationale: "",
    };
    this.expertRuleStatus = "";
  },
  submitExpertRule: async function () {
    this.expertBusy = true;
    this.expertRuleStatus = "";
    try {
      const f = this.expertRuleForm;
      const res = await postJson("/expert/api/v1/rules", {
        rule_id: (f.rule_id || "").trim() || null,
        plant_id: f.plant_id,
        stage: f.stage || null,
        risk_kind: f.risk_kind,
        min_level: f.min_level,
        action: f.action,
        priority: f.priority,
        rationale: (f.rationale || "").trim() || null,
      }, this.authToken);
      if (!res.ok) {
        this.expertRuleStatus = (res.body && res.body.error) || "Gagal menyimpan aturan.";
        this.expertRuleStatusType = "error";
        return;
      }
      const saved = res.body;
      this.expertRuleStatus = "Aturan " + saved.rule_id + " tersimpan sebagai " + saved.version + ".";
      this.expertRuleStatusType = "ok";
      this.expertRulesFilter = saved.plant_id;
      this.resetExpertRuleForm();
      this.expertRuleForm.plant_id = saved.plant_id;
      await this.loadExpertRules(saved.plant_id);
    } catch (_) {
      this.expertRuleStatus = "Gagal terhubung ke layanan sistem pakar.";
      this.expertRuleStatusType = "error";
    } finally {
      this.expertBusy = false;
    }
  },
  submitExpertAssign: async function () {
    this.expertBusy = true;
    this.expertAssignStatus = "";
    try {
      const f = this.expertAssignForm;
      const res = await postJson("/expert/api/v1/plots", {
        plot_id: (f.plot_id || "").trim() || null,
        plant_id: f.plant_id,
      }, this.authToken);
      if (!res.ok) {
        this.expertAssignStatus = (res.body && res.body.error) || "Gagal menandai petak.";
        this.expertAssignStatusType = "error";
        return;
      }
      const a = res.body;
      this.expertAssignStatus = "Petak " + a.plot_id + " ditandai menanam " + a.plant_id + ".";
      this.expertAssignStatusType = "ok";
      this.expertAssignForm.plot_id = "";
      this.expertPlotsFilter = a.plant_id;
      await this.loadExpertPlots(a.plant_id);
    } catch (_) {
      this.expertAssignStatus = "Gagal terhubung ke layanan sistem pakar.";
      this.expertAssignStatusType = "error";
    } finally {
      this.expertBusy = false;
    }
  },
};
