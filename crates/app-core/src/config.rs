//! Start-up settings: flags beat environment variables, which beat the defaults.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Config {
    pub db: PathBuf,
    pub media: PathBuf,
    pub bench: bool,
    pub simulate: bool,
    pub downloads: Option<PathBuf>,
    pub caps: Option<Vec<String>>,
    /// The team server's address given at start (`--server`, `TAKES_SERVER`); the sign-in screen starts with it.
    pub server: Option<String>,
    /// Replaces the app's local data folder (`--data`, `TAKES_DATA`): settings, accounts and the default database.
    pub data: Option<PathBuf>,
    /// Run on local files without a server (`--local`, `TAKES_LOCAL=1`).
    pub local: bool,
    /// True when `--db`, `--media`, `TAKES_DB` or `TAKES_MEDIA` was given: those files are used instead of the account's.
    pub explicit_paths: bool,
}

/// Local runs on local files with the simulator or the bench; Server runs against the team server after sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Local,
    Server,
}

impl Config {
    pub fn mode(&self) -> Mode {
        if self.bench || self.simulate || self.local {
            Mode::Local
        } else {
            Mode::Server
        }
    }

    /// The bench's own commands (`bench_report`, `exit_app`) refuse unless the app runs in bench mode.
    pub fn bench_only(&self, command: &str) -> Result<(), String> {
        if self.bench {
            Ok(())
        } else {
            Err(format!("{command} works only in bench mode (start the app with --bench)"))
        }
    }
}

/// The team server this build was made for (`TAKES_DEFAULT_SERVER` when the app was compiled: the release tool sets
/// it from its `server` setting). The sign-in screen starts with it when no address was given at start and none is
/// saved. A build without it has none, and a person can always type another.
pub fn default_server() -> Option<String> {
    let built = option_env!("TAKES_DEFAULT_SERVER")?.trim();
    if built.is_empty() {
        return None;
    }
    crate::remote::check_server_url(built).ok()
}

/// `args` includes the program name. Flags: `--db <path>`, `--media <path>`, `--bench`, `--simulate`, `--local`,
/// `--downloads <folder>`, `--caps <a,b|none>`, `--server <url>`, `--data <dir>`. Variables: `TAKES_DB`, `TAKES_MEDIA`,
/// `TAKES_BENCH=1`, `TAKES_SIMULATE=1`, `TAKES_LOCAL=1`, `TAKES_DOWNLOADS`, `TAKES_CAPS`, `TAKES_SERVER`, `TAKES_DATA`.
/// The default database and media folder live in the data folder (`--data`, else `default_dir`).
pub fn parse_config(args: &[String], env: &dyn Fn(&str) -> Option<String>, default_dir: &Path) -> Config {
    let mut db = None;
    let mut media = None;
    let mut bench = false;
    let mut simulate = false;
    let mut downloads = None;
    let mut caps = None;
    let mut server = None;
    let mut data = None;
    let mut local = false;
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--db" => db = it.next().map(PathBuf::from),
            "--media" => media = it.next().map(PathBuf::from),
            "--bench" => bench = true,
            "--simulate" => simulate = true,
            "--downloads" => downloads = it.next().map(PathBuf::from),
            "--caps" => caps = it.next().cloned(),
            "--server" => server = it.next().cloned(),
            "--data" => data = it.next().map(PathBuf::from),
            "--local" => local = true,
            _ => {}
        }
    }
    let db = db.or_else(|| env("TAKES_DB").map(PathBuf::from));
    let media = media.or_else(|| env("TAKES_MEDIA").map(PathBuf::from));
    let explicit_paths = db.is_some() || media.is_some();
    let data = data.or_else(|| env("TAKES_DATA").map(PathBuf::from));
    let base = data.clone().unwrap_or_else(|| default_dir.to_path_buf());
    Config {
        db: db.unwrap_or_else(|| base.join("takes.db")),
        media: media.unwrap_or_else(|| base.join("media")),
        bench: bench || env("TAKES_BENCH").as_deref() == Some("1"),
        simulate: simulate || env("TAKES_SIMULATE").as_deref() == Some("1"),
        downloads: downloads.or_else(|| env("TAKES_DOWNLOADS").map(PathBuf::from)),
        caps: caps.or_else(|| env("TAKES_CAPS")).map(|c| parse_caps(&c)),
        server: server.or_else(|| env("TAKES_SERVER")),
        data,
        local: local || env("TAKES_LOCAL").as_deref() == Some("1"),
        explicit_paths,
    }
}

/// The start-up flags in one line, for `--help` and for a refused start.
pub const USAGE: &str = "takes-app [--server <url>] [--data <folder>] [--downloads <folder>] [--local] [--simulate] \
[--bench] [--db <file>] [--media <folder>] [--caps <a,b|none>]";

/// Why this start must stop before anything is opened, when it must. `--help` gives the flags. A test build (a debug
/// build, or a program run out of cargo's `target` folder) also stops on a flag it does not know and when it is given
/// no data folder of its own (`--data`, `TAKES_DATA`): with none it would open the installed app's folder and bring
/// that app's database to its own, newer level, which the installed app then refuses. That happened once, on
/// 2026-11-23, with `takes-app.exe --help`.
pub fn start_refusal(args: &[String], env: &dyn Fn(&str) -> Option<String>, test_build: bool) -> Option<String> {
    const WITH_VALUE: [&str; 6] = ["--db", "--media", "--downloads", "--caps", "--server", "--data"];
    const PLAIN: [&str; 3] = ["--bench", "--simulate", "--local"];
    let mut own_data = env("TAKES_DATA").is_some();
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        if matches!(a.as_str(), "--help" | "-h" | "/?") {
            return Some(USAGE.to_string());
        }
        if WITH_VALUE.contains(&a.as_str()) {
            own_data |= a == "--data";
            it.next();
        } else if test_build && !PLAIN.contains(&a.as_str()) {
            return Some(format!("{a} is not a flag of this app.\n{USAGE}"));
        }
    }
    (test_build && !own_data).then(|| {
        format!("A test build never opens the installed app's data: start it with --data <a folder of its own>.\n{USAGE}")
    })
}

/// `none` (or an empty list) means no capabilities; otherwise a comma-separated list.
fn parse_caps(list: &str) -> Vec<String> {
    if list.trim() == "none" {
        return Vec::new();
    }
    list.split(',').map(str::trim).filter(|c| !c.is_empty()).map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(a: &[&str]) -> Vec<String> {
        a.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn defaults_flags_and_environment() {
        let d = std::path::Path::new("C:/x");
        let none = |_: &str| None;
        let c = parse_config(&s(&["app.exe"]), &none, d);
        assert_eq!((c.db, c.media, c.bench), (d.join("takes.db"), d.join("media"), false));
        let c = parse_config(&s(&["app.exe", "--bench", "--db", "D:/a.db", "--media", "D:/m"]), &none, d);
        assert_eq!((c.db, c.media, c.bench), ("D:/a.db".into(), "D:/m".into(), true));
        let env = |k: &str| match k {
            "TAKES_DB" => Some("E:/e.db".to_string()),
            "TAKES_BENCH" => Some("1".to_string()),
            _ => None,
        };
        let c = parse_config(&s(&["app.exe"]), &env, d);
        assert_eq!((c.db, c.media, c.bench), ("E:/e.db".into(), d.join("media"), true));
        let c = parse_config(&s(&["app.exe", "--db", "D:/a.db"]), &env, d);
        assert_eq!(c.db, std::path::PathBuf::from("D:/a.db"));
    }

    #[test]
    fn simulate_downloads_and_caps() {
        let d = std::path::Path::new("C:/x");
        let none = |_: &str| None;
        let c = parse_config(&s(&["app.exe", "--simulate", "--downloads", "D:/d", "--caps", "web_search"]), &none, d);
        assert!(c.simulate);
        assert_eq!(c.downloads, Some("D:/d".into()));
        assert_eq!(c.caps, Some(vec!["web_search".to_string()]));
        let c = parse_config(&s(&["app.exe", "--caps", "none"]), &none, d);
        assert_eq!(c.caps, Some(vec![]));
        let c = parse_config(&s(&["app.exe", "--caps", "a,b"]), &none, d);
        assert_eq!(c.caps, Some(vec!["a".to_string(), "b".to_string()]));
        let c = parse_config(&s(&["app.exe"]), &none, d);
        assert_eq!((c.simulate, c.downloads, c.caps), (false, None, None));
        let env = |k: &str| (k == "TAKES_SIMULATE").then(|| "1".to_string());
        assert!(parse_config(&s(&["app.exe"]), &env, d).simulate);
        let env = |k: &str| match k {
            "TAKES_DOWNLOADS" => Some("E:/dl".to_string()),
            "TAKES_CAPS" => Some("none".to_string()),
            _ => None,
        };
        let c = parse_config(&s(&["app.exe"]), &env, d);
        assert_eq!((c.downloads, c.caps), (Some("E:/dl".into()), Some(vec![])));
    }

    #[test]
    fn modes_servers_data_folders_and_explicit_paths() {
        let d = std::path::Path::new("C:/x");
        let none = |_: &str| None;
        let c = parse_config(&s(&["app.exe"]), &none, d);
        assert_eq!((c.mode(), c.server.clone(), c.data.clone(), c.local, c.explicit_paths), (Mode::Server, None, None, false, false));
        for flag in ["--bench", "--simulate", "--local"] {
            assert_eq!(parse_config(&s(&["app.exe", flag]), &none, d).mode(), Mode::Local, "{flag}");
        }
        let c = parse_config(&s(&["app.exe", "--server", "https://t.example", "--data", "D:/data"]), &none, d);
        assert_eq!((c.server.as_deref(), c.data.clone()), (Some("https://t.example"), Some("D:/data".into())));
        // the data folder holds the default files
        assert_eq!((c.db, c.media, c.explicit_paths), ("D:/data/takes.db".into(), "D:/data/media".into(), false));
        assert!(parse_config(&s(&["app.exe", "--db", "D:/a.db"]), &none, d).explicit_paths);
        assert!(parse_config(&s(&["app.exe", "--media", "D:/m"]), &none, d).explicit_paths);
        let env = |k: &str| match k {
            "TAKES_SERVER" => Some("https://e.example".to_string()),
            "TAKES_DATA" => Some("E:/data".to_string()),
            "TAKES_LOCAL" => Some("1".to_string()),
            "TAKES_MEDIA" => Some("E:/m".to_string()),
            _ => None,
        };
        let c = parse_config(&s(&["app.exe"]), &env, d);
        assert_eq!((c.server.as_deref(), c.data.clone(), c.mode()), (Some("https://e.example"), Some("E:/data".into()), Mode::Local));
        assert_eq!((c.db, c.media, c.explicit_paths), ("E:/data/takes.db".into(), "E:/m".into(), true));
        let c = parse_config(&s(&["app.exe", "--server", "https://f.example"]), &env, d);
        assert_eq!(c.server.as_deref(), Some("https://f.example"));
    }

    #[test]
    fn bench_commands_refuse_outside_bench_mode() {
        let d = std::path::Path::new("C:/x");
        let none = |_: &str| None;
        let normal = parse_config(&s(&["app.exe"]), &none, d);
        let err = normal.bench_only("exit_app").unwrap_err();
        assert!(err.contains("exit_app") && err.contains("--bench"), "{err}");
        assert_eq!(parse_config(&s(&["app.exe", "--bench"]), &none, d).bench_only("exit_app"), Ok(()));
    }
}
