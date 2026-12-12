//! Config directory and the saved connection state.
//!
//! `connections.tsv` in the config directory holds the last connection (and whether it
//! was open, so it is reopened on start) plus a list of recently used providers.

use std::path::PathBuf;

/// `$XDG_CONFIG_HOME/ember-viewer`, `~/.config/ember-viewer`, or `%APPDATA%\ember-viewer`.
pub fn config_dir() -> Option<PathBuf> {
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
    Some(base.join("ember-viewer"))
}

/// Write `contents` to `file` atomically, creating the directory if needed.
pub fn write_atomic(file: &std::path::Path, contents: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, contents)?;
    std::fs::rename(&tmp, file)
}

const MAX_RECENT: usize = 12;

pub type Endpoint = (String, u16);

pub struct ConnectionStore {
    file: Option<PathBuf>,
    /// The last provider connected to.
    pub last: Option<Endpoint>,
    /// The connection was open when the app last ran: reopen it on start.
    pub open: bool,
    /// Most recent first.
    pub recent: Vec<Endpoint>,
}

impl ConnectionStore {
    pub fn load() -> Self {
        Self::load_from(config_dir().map(|d| d.join("connections.tsv")))
    }

    pub fn load_from(file: Option<PathBuf>) -> Self {
        let mut s = ConnectionStore {
            file,
            last: None,
            open: false,
            recent: vec![],
        };
        let Some(text) = s
            .file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
        else {
            return s;
        };
        for line in text.lines() {
            let cols: Vec<&str> = line.split('\t').collect();
            match cols[..] {
                ["last", host, port, open] => {
                    if let Ok(port) = port.parse() {
                        s.last = Some((host.to_string(), port));
                        s.open = open == "1";
                    }
                }
                ["recent", host, port] => {
                    if let Ok(port) = port.parse() {
                        s.recent.push((host.to_string(), port));
                    }
                }
                _ => {}
            }
        }
        s.recent.truncate(MAX_RECENT);
        s
    }

    pub fn file(&self) -> Option<&std::path::Path> {
        self.file.as_deref()
    }

    /// The user opened a connection.
    pub fn opened(&mut self, host: &str, port: u16) {
        self.last = Some((host.to_string(), port));
        self.open = true;
    }

    /// The user closed the connection: don't reopen it on the next start.
    pub fn closed(&mut self) {
        self.open = false;
    }

    /// A connection succeeded: put it at the top of the recent list.
    pub fn add_recent(&mut self, host: &str, port: u16) {
        self.recent.retain(|(h, p)| !(h == host && *p == port));
        self.recent.insert(0, (host.to_string(), port));
        self.recent.truncate(MAX_RECENT);
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut out = String::from("# ember-viewer connections\n");
        if let Some((h, p)) = &self.last {
            out += &format!("last\t{h}\t{p}\t{}\n", if self.open { 1 } else { 0 });
        }
        for (h, p) in &self.recent {
            out += &format!("recent\t{h}\t{p}\n");
        }
        write_atomic(file, &out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("ember-viewer-conn-{}", std::process::id()));
        let file = dir.join("connections.tsv");
        let mut s = ConnectionStore::load_from(Some(file.clone()));
        assert!(s.last.is_none() && !s.open);
        s.opened("10.0.0.1", 9000);
        s.add_recent("10.0.0.2", 9001);
        s.add_recent("10.0.0.1", 9000);
        s.add_recent("10.0.0.2", 9001);
        s.save().unwrap();

        let mut l = ConnectionStore::load_from(Some(file.clone()));
        assert_eq!(l.last, Some(("10.0.0.1".into(), 9000)));
        assert!(l.open);
        assert_eq!(
            l.recent,
            vec![("10.0.0.2".into(), 9001), ("10.0.0.1".into(), 9000)]
        );
        l.closed();
        l.save().unwrap();
        assert!(!ConnectionStore::load_from(Some(file)).open);
        let _ = std::fs::remove_dir_all(dir);
    }
}
