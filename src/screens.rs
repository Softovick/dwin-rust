//! The `ui.json` contract written next to DWIN_SET.
//!
//! It tells a host which background library carries each page, so switching a page with a
//! split background set is one call: `Screens::load("out/ui.json")?.show_page(&mut d, 3)`.

use crate::{Display, Transport};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Splash {
    #[serde(default)]
    pub page: u16,
    #[serde(default)]
    pub work_page: u16,
}

/// A parsed `ui.json`.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct Screens {
    #[serde(default)]
    pub screen: [u32; 2],
    #[serde(default)]
    pub direction: u16,
    #[serde(default)]
    pub primary_icl: u8,
    #[serde(default)]
    pub pages: BTreeMap<String, u8>,
    #[serde(default)]
    pub splash: Option<Splash>,
}

impl Screens {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        Self::from_json(&text).map_err(|e| e.to_string())
    }

    pub fn from_json(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    pub fn page_icl(&self, page: u16) -> u8 {
        self.pages
            .get(&page.to_string())
            .copied()
            .unwrap_or(self.primary_icl)
    }

    /// Leaves the optional boot splash and shows the application's first page.
    pub fn show_work_page<T: Transport>(&self, dev: &mut Display<T>) -> crate::Result<()> {
        let work = self.splash.as_ref().map_or(0, |s| s.work_page);
        let page = if work != 0 {
            work
        } else if self.pages.contains_key("0") {
            1
        } else {
            0
        };
        self.show_page(dev, page)
    }

    pub fn show_page<T: Transport>(&self, dev: &mut Display<T>, page: u16) -> crate::Result<()> {
        dev.show_page(page, Some(self.page_icl(page)))
    }
}
