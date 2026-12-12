//! On-disk store for user slider ranges, kept per provider (`host:port`).
//!
//! File: `$XDG_CONFIG_HOME/ember-viewer/slider-ranges.tsv` (falls back to `~/.config/…`,
//! or `%APPDATA%\ember-viewer\…` on Windows). One line per parameter:
//! `provider <TAB> path <TAB> min <TAB> max <TAB> step`, with `-` for "not set".

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use super::RangeOverride;
use crate::ember::glow::Path;
use crate::model::{parse_path, path_to_string};

pub struct RangeStore {
    file: Option<PathBuf>,
    all: BTreeMap<String, BTreeMap<Path, RangeOverride>>,
}

fn config_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            if cfg!(windows) {
                std::env::var_os("APPDATA").map(PathBuf::from)
            } else {
                None
            }
        })
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("ember-viewer").join("slider-ranges.tsv"))
}

fn fmt(v: Option<f64>) -> String {
    // `Display` for f64 is the shortest representation that round-trips.
    v.map_or("-".into(), |x| x.to_string())
}

fn parse(s: &str) -> Option<Option<f64>> {
    match s.trim() {
        "-" | "" => Some(None),
        x => x.parse::<f64>().ok().filter(|v| v.is_finite()).map(Some),
    }
}

impl RangeStore {
    /// Load from the default location; a missing or unreadable file gives an empty store.
    pub fn load() -> Self {
        Self::load_from(config_file())
    }

    pub fn load_from(file: Option<PathBuf>) -> Self {
        let mut all: BTreeMap<String, BTreeMap<Path, RangeOverride>> = BTreeMap::new();
        if let Some(text) = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
            for line in text.lines() {
                if line.starts_with('#') || line.trim().is_empty() {
                    continue;
                }
                let cols: Vec<&str> = line.split('\t').collect();
                let [provider, path, min, max, step] = cols[..] else {
                    continue;
                };
                let (Some(path), Some(min), Some(max), Some(step)) =
                    (parse_path(path), parse(min), parse(max), parse(step))
                else {
                    continue;
                };
                let o = RangeOverride { min, max, step };
                if !path.is_empty() && o.is_active() {
                    all.entry(provider.to_string()).or_default().insert(path, o);
                }
            }
        }
        RangeStore { file, all }
    }

    pub fn file(&self) -> Option<&std::path::Path> {
        self.file.as_deref()
    }

    pub fn get(&self, provider: &str) -> HashMap<Path, RangeOverride> {
        self.all
            .get(provider)
            .map(|m| m.iter().map(|(k, v)| (k.clone(), *v)).collect())
            .unwrap_or_default()
    }

    /// Replace the ranges of `provider`. Returns true if anything changed.
    pub fn set(&mut self, provider: &str, ranges: &HashMap<Path, RangeOverride>) -> bool {
        let new: BTreeMap<Path, RangeOverride> = ranges
            .iter()
            .filter(|(_, o)| o.is_active())
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        let old = self.all.get(provider);
        if old.map_or(new.is_empty(), |o| *o == new) {
            return false;
        }
        if new.is_empty() {
            self.all.remove(provider);
        } else {
            self.all.insert(provider.to_string(), new);
        }
        true
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut out =
            String::from("# ember-viewer slider ranges: provider\tpath\tmin\tmax\tstep\n");
        for (provider, ranges) in &self.all {
            for (path, o) in ranges {
                out += &format!(
                    "{provider}\t{}\t{}\t{}\t{}\n",
                    path_to_string(path),
                    fmt(o.min),
                    fmt(o.max),
                    fmt(o.step)
                );
            }
        }
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Write atomically.
        let tmp = file.with_extension("tsv.tmp");
        std::fs::write(&tmp, out)?;
        std::fs::rename(&tmp, file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load_roundtrip() {
        let dir = std::env::temp_dir().join(format!("ember-viewer-test-{}", std::process::id()));
        let file = dir.join("ranges.tsv");
        let mut s = RangeStore::load_from(Some(file.clone()));
        let mut r = HashMap::new();
        r.insert(
            vec![1, 2, 3],
            RangeOverride {
                min: Some(-0.1),
                max: Some(12.5),
                step: None,
            },
        );
        r.insert(
            vec![4],
            RangeOverride {
                min: None,
                max: None,
                step: Some(5.0),
            },
        );
        r.insert(vec![5], RangeOverride::default()); // inactive: not stored
        assert!(s.set("10.0.0.1:9000", &r));
        assert!(!s.set("10.0.0.1:9000", &r));
        s.save().unwrap();

        let l = RangeStore::load_from(Some(file));
        let got = l.get("10.0.0.1:9000");
        assert_eq!(got.len(), 2);
        assert_eq!(got[&vec![1, 2, 3]], r[&vec![1, 2, 3]]);
        assert_eq!(got[&vec![4]], r[&vec![4]]);
        assert!(l.get("other:9000").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
