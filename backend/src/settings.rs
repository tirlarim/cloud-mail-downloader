use crate::stats::PERIODS;
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    En,
    Ru,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub default_directory: Option<String>,
    pub max_active: Option<usize>,
    pub connections_per_file: u32,
    pub theme: Option<Theme>,
    pub language: Language,
    pub chart_period: String,
    pub pause_chart_when_idle: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            default_directory: None,
            max_active: Some(3),
            connections_per_file: 8,
            theme: None,
            language: Language::default(),
            chart_period: "1m".into(),
            pause_chart_when_idle: true,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SettingsUpdate {
    #[serde(default, deserialize_with = "deserialize_nullable")]
    pub default_directory: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_nullable")]
    pub max_active: Option<Option<usize>>,
    pub connections_per_file: Option<u32>,
    pub theme: Option<Theme>,
    pub language: Option<Language>,
    pub chart_period: Option<String>,
    pub pause_chart_when_idle: Option<bool>,
}

fn deserialize_nullable<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    // A missing field leaves the setting alone. JSON null clears it.
    Option::deserialize(deserializer).map(Some)
}

impl Settings {
    pub(crate) fn apply(&mut self, update: SettingsUpdate, limit_overridden: bool) -> Result<()> {
        if let Some(limit) = update.max_active {
            ensure!(
                !limit_overridden,
                "The active task limit is set by CLOUDMAIL_CONCURRENT_DOWNLOADS"
            );
            if let Some(limit) = limit {
                validate_max_active(limit)?;
            }
            self.max_active = limit;
        }
        if let Some(connections) = update.connections_per_file {
            validate_connections(connections)?;
            self.connections_per_file = connections;
        }
        if let Some(directory) = update.default_directory {
            self.default_directory = directory;
        }
        if let Some(theme) = update.theme {
            self.theme = Some(theme);
        }
        if let Some(language) = update.language {
            self.language = language;
        }
        if let Some(period) = update.chart_period {
            ensure!(PERIODS.contains(&period.as_str()), "Unknown chart period");
            self.chart_period = period;
        }
        if let Some(pause) = update.pause_chart_when_idle {
            self.pause_chart_when_idle = pause;
        }
        Ok(())
    }
}

pub fn validate_max_active(value: usize) -> Result<()> {
    ensure!(
        (1..=16).contains(&value),
        "Concurrent downloads must be between 1 and 16"
    );
    Ok(())
}

pub(crate) fn validate_connections(value: u32) -> Result<()> {
    ensure!(
        (1..=16).contains(&value),
        "Connections must be between 1 and 16"
    );
    Ok(())
}
