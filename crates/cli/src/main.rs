//! `takes`: the Takes team server from the command line, made to be driven by Claude Code. Short ids (`p12`, `b42`,
//! `g8k3`), one-line replies (`--json` for the server's own answer), files in and out as paths, and one-line errors that
//! say what to do. `takes help <command>` explains each command. `takes mcp` is the same program as an MCP server over
//! stdio (the agent door, `mcp/`).
//!
//! Making happens in the app on the person's laptop. So the commands that make something, or hand a made file over
//! (`submit`, `ref add`, `retry`, `cancel`, `pull`, and `sheet`, which cuts its frames from the made files), ask the
//! app that runs on this computer (`door.rs`), which sends them as its own; with the app closed they say so in one
//! line and send nothing. Everything else reads the team server as before.
//!
//! Exit codes: 0 done; 1 an error (the line says why); 2 `wait` ran out of time with videos still in the making.

mod cmd;
mod creds;
mod door;
mod files;
mod fmt;
mod font;
mod http;
mod manage;
mod mcp;
mod sheet;
mod submit;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// A failure: one line for the person (or Claude), saying what to do. Never a token or a password.
#[derive(Debug)]
pub struct Fail(pub String);

const MANIFEST_HELP: &str = "\
The manifest is JSON Lines: an optional first line of shared defaults (a line without \"key\"; it may name
\"batch\", \"project\" and \"model\"), then one line per video. A row's own fields win over the defaults.

  {\"batch\": \"hooks-v1\", \"duration\": 6, \"ratio\": \"9:16\"}
  {\"key\": \"B012-a\", \"prompt\": \"A woman opens the jar.\", \"start\": \"frames/B012.png\"}
  {\"key\": \"B013-a\", \"prompt\": \"Slow push in on @Image1.\", \"images\": [\"refs/jar.png\"]}

key: your own id for the row (1-64 characters, unique in the manifest); it names the video in ls, sheets and pull.
Files: start, end, source, image(s), video(s), audio(s) or refs:[{role,path}] - paths relative to the manifest.
Mode: made from the files (source: edit, start: frames, other files: refs, none: text) unless \"mode\" is given.
Settings: duration, ratio, resolution, sound, ... (takes models <id> lists them). note/comment are ignored.

The batch is found again by its name (header \"batch\", --name, else the file name): sending the same manifest again
never makes a row twice, so a run cut short is simply run again. Rejected rows go to <manifest>.rejected.tsv.
--dry-run checks the files, the rules and the limits and sends nothing (files are still put into the app).
Tavio Generator must be open on this laptop, signed in as you: the app sends the rows and this laptop makes them.";

#[derive(Parser, Debug)]
#[command(
    name = "takes",
    version,
    about = "Make videos on the Takes team server from the command line (and from Claude Code).",
    after_help = "Start: takes login <server> <email>, then takes agent-token new (so Claude's work is marked actor=agent).\n\
                  Loop: status -> project new -> submit --dry-run -> submit -> wait -> sheet -> retry / pull.\n\
                  Exit codes: 0 done, 1 error (one line says why), 2 wait timed out."
)]
struct Cli {
    /// Print the server's JSON answer instead of the short reply
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Sign in: takes login <server> <email> (password from TAKES_PASSWORD or one line on stdin; token kept in the keychain)
    Login {
        /// The server address, e.g. https://takes.example.com
        server: String,
        email: String,
    },
    /// Sign out on this computer: revokes its agent token, ends the sign-in, forgets both
    Logout,
    /// Who you are and what is in the making: user=.. role=.. actor=.. running=.. queued=..
    Status,
    /// The models on this server, or one model's modes and settings
    Models {
        /// A model id, e.g. seedance-2.5
        id: Option<String>,
    },
    /// Projects: new "<name>" | ls
    Project {
        #[command(subcommand)]
        action: ProjectCmd,
    },
    /// Reference files: add <paths...> (each put into the open app once, deduplicated by content)
    Ref {
        #[command(subcommand)]
        action: RefCmd,
    },
    /// Send a manifest (JSON Lines, one video per row) as one batch, through the open app: this laptop makes it
    #[command(after_help = MANIFEST_HELP)]
    Submit {
        /// The project: its short id (p12), id or name
        #[arg(short = 'p', long)]
        project: Option<String>,
        /// The manifest file (.jsonl)
        #[arg(short = 'f', long)]
        file: PathBuf,
        /// Check everything and send nothing
        #[arg(long)]
        dry_run: bool,
        /// The batch name (default: the manifest's "batch", else its file name)
        #[arg(long)]
        name: Option<String>,
    },
    /// Wait until nothing of a batch is in the making: b42 done=.. fail=.. running=.. (exit 2 if --timeout passes first)
    Wait {
        batch: String,
        /// Seconds to wait at most (run wait again to keep waiting)
        #[arg(long, default_value_t = 540)]
        timeout: u64,
    },
    /// List videos, compactly: short id, key, state, detail; then total=.. shown=.. next=..
    Ls {
        /// Only this batch (its rows in the order they were sent); without it, your newest first
        #[arg(short = 'b', long)]
        batch: Option<String>,
        /// Only this project
        #[arg(short = 'p', long)]
        project: Option<String>,
        /// queued, running, active, done, failed (fail) or cancelled; a comma list is fine
        #[arg(long)]
        state: Option<String>,
        /// Only the row with this key
        #[arg(long)]
        key: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: u32,
        /// The next= id of the previous page
        #[arg(long)]
        after: Option<String>,
        /// Print only these fields, tab-separated (e.g. short,key,state,error_code)
        #[arg(long)]
        fields: Option<String>,
    },
    /// One video in full (settings, prompt, files, error)
    Show {
        /// Its short id (g8k3) or id
        id: String,
        /// Print only these fields, tab-separated
        #[arg(long)]
        fields: Option<String>,
    },
    /// Contact sheets of a batch's finished videos (about 12 videos x 3 frames per JPEG, labelled); prints their paths.
    /// The frames are cut from the files on this laptop, so the app must be open
    Sheet {
        batch: String,
        /// Videos per sheet
        #[arg(long, default_value_t = 12)]
        per: usize,
        /// The folder for the sheets (default: ./takes-sheets)
        #[arg(long)]
        to: Option<PathBuf>,
    },
    /// Send a batch's failed videos again, as a new batch: b43 n=.. (the same call again sends nothing twice)
    Retry {
        batch: String,
        /// The failed videos (the only choice so far)
        #[arg(long)]
        failed: bool,
        /// Change a setting on every row, e.g. --set duration=6 --set ratio=16:9
        #[arg(long = "set", value_name = "KEY=VALUE")]
        set: Vec<String>,
        /// Check and send nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Copy a batch's finished files from this laptop into a folder as <key>.mp4: N files -> <dir> (a second pull
    /// skips what it has); without --to, print where each file is
    Pull {
        batch: String,
        /// The folder to copy them into (left out: nothing is copied, each file's own place is printed)
        #[arg(long)]
        to: Option<PathBuf>,
    },
    /// Spending, grouped (a manager's token only)
    Cost {
        /// user, project, model, provider or actor
        #[arg(long, default_value = "user")]
        by: String,
        /// 7d, 24h, 4w, today, month or a date (2026-11-01)
        #[arg(long, default_value = "7d")]
        since: String,
    },
    /// Cancel a batch's queued videos (b42), or one queued video (g8k3); videos already sent run on
    Cancel { id: String },
    /// Agent tokens: new | ls | revoke <id>. With one, this computer's takes acts as an agent (actor=agent)
    #[command(name = "agent-token")]
    AgentToken {
        #[command(subcommand)]
        action: TokenCmd,
    },
    /// For managers: models | model <id> [--allow setting=values] [--enable|--disable] | routes <id> <key label>...
    Manage {
        #[command(subcommand)]
        action: ManageCmd,
    },
    /// The agent door: an MCP server over stdio for Claude Code and other agents (tools only; see docs/agent/TOOLS.md)
    Mcp {
        /// Print the reference of every tool, in Markdown (with --json: the table as JSON), and stop
        #[arg(long)]
        print_tools: bool,
    },
}

#[derive(Subcommand, Debug)]
enum ManageCmd {
    /// Every model: on or off, the allowed settings, and the keys that serve it in order
    Models,
    /// One model; with a flag, change it for everyone
    Model {
        /// A model id, e.g. seedance-2.5
        id: String,
        /// Limit a setting to these values, e.g. --allow resolution=480p or --allow duration=5,10 (the other settings keep
        /// their limits; --allow resolution= lifts that limit)
        #[arg(long = "allow", value_name = "SETTING=VALUES")]
        allow: Vec<String>,
        /// Switch the model on
        #[arg(long, conflicts_with = "disable")]
        enable: bool,
        /// Switch the model off (new requests for it are refused; what is being made finishes)
        #[arg(long)]
        disable: bool,
    },
    /// The keys that serve a model, by their labels, in this order (a key left out is switched off for the model);
    /// without labels, shows the model
    Routes {
        /// A model id, e.g. seedance-2.5
        id: String,
        /// Key labels as takes manage models shows them
        labels: Vec<String>,
    },
}

#[derive(Subcommand, Debug)]
enum ProjectCmd {
    /// Make a project (the same name again answers the same project): p12  <name>
    New { name: String },
    /// Your projects: p12  <name>  videos=..  last=..
    Ls,
}

#[derive(Subcommand, Debug)]
enum RefCmd {
    /// Put files into the open app, which keeps them and tells the server about them: r1a2b3c <name>
    Add {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
    },
}

#[derive(Subcommand, Debug)]
enum TokenCmd {
    /// Make an agent token with your own sign-in and keep it in the keychain (never printed)
    New {
        #[arg(long)]
        name: Option<String>,
    },
    /// Your agent tokens
    Ls,
    /// Revoke one (it stops working at once)
    Revoke { id: String },
}

fn run(cli: Cli) -> Result<i32, Fail> {
    let json = cli.json;
    match cli.command {
        Command::Login { server, email } => cmd::login(&server, &email, json),
        Command::Logout => cmd::logout(json),
        Command::AgentToken { action: TokenCmd::New { name } } => cmd::token_new(name.as_deref(), json),
        // the door starts without a sign-in: each tool says how to sign in until there is one
        Command::Mcp { print_tools: true } => Ok(mcp::print_tools(json)),
        Command::Mcp { print_tools: false } => Ok(mcp::serve()),
        command => {
            let c = creds::active()?;
            match command {
                Command::Status => cmd::status(&c, json),
                Command::Models { id } => cmd::models(&c, id.as_deref(), json),
                Command::Project { action: ProjectCmd::New { name } } => cmd::project_new(&c, &name, json),
                Command::Project { action: ProjectCmd::Ls } => cmd::project_ls(&c, json),
                Command::Ref { action: RefCmd::Add { paths } } => cmd::ref_add(&c, &paths, json),
                Command::Submit { project, file, dry_run, name } => submit::submit(&c, json, project.as_deref(), &file, dry_run, name.as_deref()),
                Command::Wait { batch, timeout } => cmd::wait(&c, &batch, timeout, json),
                Command::Ls { batch, project, state, key, limit, after, fields } => {
                    let args = cmd::LsArgs {
                        batch: batch.as_deref(),
                        project: project.as_deref(),
                        state: state.as_deref(),
                        key: key.as_deref(),
                        limit,
                        after: after.as_deref(),
                        fields: fields.as_deref(),
                    };
                    cmd::ls(&c, &args, json)
                }
                Command::Show { id, fields } => cmd::show(&c, &id, fields.as_deref(), json),
                Command::Sheet { batch, per, to } => cmd::sheet(&c, &batch, per, to.as_deref(), json),
                Command::Retry { batch, failed, set, dry_run } => cmd::retry(&c, &batch, failed, &set, dry_run, json),
                Command::Pull { batch, to } => cmd::pull(&c, &batch, to.as_deref(), json),
                Command::Cost { by, since } => cmd::cost(&c, &by, &since, json),
                Command::Cancel { id } => cmd::cancel(&c, &id, json),
                Command::AgentToken { action: TokenCmd::Ls } => cmd::token_ls(&c, json),
                Command::AgentToken { action: TokenCmd::Revoke { id } } => cmd::token_revoke(&c, &id, json),
                Command::Manage { action: ManageCmd::Models } => manage::models(&c, json),
                Command::Manage { action: ManageCmd::Model { id, allow, enable, disable } } => manage::model(&c, &id, &allow, enable, disable, json),
                Command::Manage { action: ManageCmd::Routes { id, labels } } => manage::routes(&c, &id, &labels, json),
                Command::Login { .. } | Command::Logout | Command::AgentToken { action: TokenCmd::New { .. } } | Command::Mcp { .. } => unreachable!("handled above"),
            }
        }
    }
}

/// The subcommand named on the command line, for the hint in a usage error.
fn named_command() -> Option<String> {
    std::env::args().skip(1).find(|a| !a.starts_with('-'))
}

fn main() {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => {
            use clap::error::ErrorKind;
            if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand) {
                let _ = e.print();
                std::process::exit(0);
            }
            // one line: clap's first sentence and where the help is
            let text = e.render().to_string();
            // the first sentence, with the indented lines that finish it (the missing arguments)
            let mut lines = text.lines().skip_while(|l| l.trim().is_empty());
            let mut first = lines.next().unwrap_or("that is not a takes command").trim().trim_start_matches("error: ").to_string();
            for more in lines.take_while(|l| l.starts_with(' ') && !l.trim().is_empty()) {
                first.push(' ');
                first.push_str(more.trim());
            }
            let tip = text.lines().map(str::trim).find(|l| l.starts_with("tip:")).map(|l| format!(" ({})", l.trim_start_matches("tip:").trim())).unwrap_or_default();
            let hint = match named_command() {
                Some(c) if c != "help" && e.kind() != ErrorKind::InvalidSubcommand => format!("takes help {c}"),
                _ => "takes help".to_string(),
            };
            eprintln!("error: {first}{tip}. See: {hint}");
            std::process::exit(1);
        }
    };
    match run(cli) {
        Ok(code) => std::process::exit(code),
        Err(Fail(line)) => {
            eprintln!("error: {line}");
            std::process::exit(1);
        }
    }
}
