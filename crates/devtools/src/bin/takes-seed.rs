use std::path::PathBuf;
use std::process::ExitCode;

use takes_client_db::Db;
use takes_devtools::{seed, SeedOptions};
use takes_media::Store;

const USAGE: &str =
    "usage: takes-seed --db <file> --media <folder> --samples <samples.json> [--items 50000] [--seed 7]";

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let (mut db, mut media, mut samples) = (None, None, None);
    let mut opt = SeedOptions { items: 50_000, seed: 7 };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{flag} needs a value\n{USAGE}"));
        match flag.as_str() {
            "--db" => db = Some(PathBuf::from(value()?)),
            "--media" => media = Some(PathBuf::from(value()?)),
            "--samples" => samples = Some(PathBuf::from(value()?)),
            "--items" => opt.items = value()?.parse()?,
            "--seed" => opt.seed = value()?.parse()?,
            _ => return Err(format!("unknown argument {flag}\n{USAGE}").into()),
        }
    }
    let (Some(db), Some(media), Some(samples)) = (db, media, samples) else {
        return Err(USAGE.into());
    };
    if let Some(parent) = db.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let mut db = Db::open(&db)?;
    let store = Store::open(media)?;
    let rep = seed(&mut db, &store, &samples, &opt)?;
    println!(
        "{} projects, {} generations, {} posters, {} reference files",
        rep.projects, rep.generations, rep.posters, rep.refs
    );
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}
