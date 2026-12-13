use serde::{Deserialize, Serialize};
use soil_contracts::{ContractError, DeviceId, PlotId, Result};

const MAX_TEXT_CHARS: usize = 100;

/// Metadata satu perangkat IoT: apa namanya, di wilayah mana, dan terpasang di petak mana.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceMeta {
    pub device_id: DeviceId,
    /// Id teks dari M2 (mis. "ESP32-GAMBUT-01"), dipakai untuk mencocokkan kiriman M2.
    pub external_id: Option<String>,
    pub name: String,
    pub region: Option<String>,
    pub plot_id: Option<PlotId>,
    pub plant: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct NewDevice {
    pub external_id: Option<String>,
    pub name: String,
    pub region: Option<String>,
    pub plot_id: Option<PlotId>,
    pub plant: Option<String>,
}

fn clean_required(label: &str, value: &str) -> Result<String> {
    let text = value.trim();
    if text.is_empty() {
        return Err(ContractError::Validation(format!("{label} kosong")));
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(ContractError::Validation(format!(
            "{label} lebih dari {MAX_TEXT_CHARS} karakter"
        )));
    }
    Ok(text.to_string())
}

fn clean_optional(label: &str, value: Option<&str>) -> Result<Option<String>> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| clean_required(label, text))
        .transpose()
}

impl DeviceMeta {
    pub fn from_new(new: NewDevice) -> Result<Self> {
        Self::from_new_with_id(DeviceId::new(), new)
    }

    pub fn from_new_with_id(device_id: DeviceId, new: NewDevice) -> Result<Self> {
        Ok(Self {
            device_id,
            external_id: clean_optional("id eksternal perangkat", new.external_id.as_deref())?,
            name: clean_required("nama perangkat", &new.name)?,
            region: clean_optional("nama wilayah", new.region.as_deref())?,
            plot_id: new.plot_id,
            plant: clean_optional("nama tanaman", new.plant.as_deref())?,
        })
    }
}

#[cfg(test)]
#[path = "tests/devices.rs"]
mod tests;
