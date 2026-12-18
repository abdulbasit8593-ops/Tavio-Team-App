//! The `takes-server` command line: serve, migrate, make the first admin, add project members, write an invite (with
//! the person's name, optionally),
//! add a provider account (its key is never an argument), set a price and route a model, check the key guard
//! (`guard check`), and connect the Google Drive
//! archive (`drive connect | status | disconnect`).

use std::io::BufRead;

use clap::{Parser, Subcommand};

use crate::auth::Role;
use crate::budgets::{Period, Scope};
use crate::{admin, Config};

#[derive(Parser, Debug)]
#[command(name = "takes-server", about = "The Takes team server")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Run the server (the default).
    Serve,
    /// Apply the database migrations and stop.
    Migrate,
    /// Accounts.
    Admin {
        #[command(subcommand)]
        action: AdminAction,
    },
    /// Projects.
    Project {
        #[command(subcommand)]
        action: ProjectAction,
    },
    /// Switch a person off (sessions ended, unsent requests cancelled) or on again.
    User {
        #[command(subcommand)]
        action: UserAction,
    },
    /// Provider accounts. The key comes from TAKES_PROVIDER_KEY, else from one line on stdin.
    Provider {
        #[command(subcommand)]
        action: ProviderAction,
    },
    /// What a provider charges (a model is not routed to a provider before this is set).
    Price {
        #[command(subcommand)]
        action: PriceAction,
    },
    /// Which provider account serves a model.
    Route {
        #[command(subcommand)]
        action: RouteAction,
    },
    /// Spending limits in USD per day or month, for the team or a person (editors never see them).
    Budget {
        #[command(subcommand)]
        action: BudgetAction,
    },
    /// The company's Google Drive: see which account is connected, or forget its sign-in. (The owner connects it in
    /// the app: Settings > Company Google Drive.)
    Drive {
        #[command(subcommand)]
        action: DriveAction,
    },
    /// Development helpers; they run only with TAKES_DEV=1.
    Dev {
        #[command(subcommand)]
        action: DevAction,
    },
    /// The key guard (TAKES_GUARD_URL, TAKES_GUARD_KEY).
    Guard {
        #[command(subcommand)]
        action: GuardAction,
    },
    /// Write an invite link for a new person.
    Invite {
        #[arg(long)]
        email: String,
        /// editor, manager or admin
        #[arg(long, value_parser = parse_role)]
        role: Role,
        /// The person's name as it shows in Slack (up to 80 characters); the account gets it when the invite is used.
        /// Without it the person types a name when joining.
        #[arg(long)]
        name: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum BudgetAction {
    /// Set a limit. Scope user without --email sets the default for everyone who has no limit of their own.
    Set {
        /// team or user
        #[arg(long)]
        scope: Scope,
        /// The person (scope user only)
        #[arg(long)]
        email: Option<String>,
        /// day or month
        #[arg(long)]
        period: Period,
        /// The limit in USD
        #[arg(long, allow_negative_numbers = true)]
        usd: f64,
    },
    /// Switch a limit off (the same selectors as set).
    Clear {
        #[arg(long)]
        scope: Scope,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        period: Period,
    },
    /// The limits that are on.
    List,
}

#[derive(Subcommand, Debug)]
pub enum DriveAction {
    /// One line: the company's Google account that is connected, since when, and how many files were sent there.
    Status,
    /// Forget the stored sign-in. Nothing in Drive is deleted.
    Disconnect,
}

#[derive(Subcommand, Debug)]
pub enum GuardAction {
    /// Asks the key guard to open something this server sealed: shows that it answers and that the two have the same
    /// secret. No API is called and no key is sent.
    Check,
}

#[derive(Subcommand, Debug)]
pub enum DevAction {
    /// Add `items` finished videos for an editor over the last 400 days, all pointing at the files of their newest
    /// finished video. Makes the project when the editor has none of that name.
    SeedHistory {
        #[arg(long)]
        email: String,
        #[arg(long)]
        project: String,
        #[arg(long)]
        items: u32,
    },
}

#[derive(Subcommand, Debug)]
pub enum AdminAction {
    /// Make an admin. The password comes from TAKES_ADMIN_PASSWORD, else from one line on stdin.
    Create {
        #[arg(long)]
        email: String,
        #[arg(long)]
        name: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum UserAction {
    /// Switch a person off: their sessions end and their requests that were never sent are cancelled.
    Disable {
        #[arg(long)]
        email: String,
    },
    /// Switch a person on again (they sign in again).
    Enable {
        #[arg(long)]
        email: String,
    },
    /// Write a reset link for a person who forgot their password (it works once, within 24 hours). For the owner,
    /// whose link nobody else can make.
    ResetLink {
        #[arg(long)]
        email: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum ProjectAction {
    /// Put a person in a project (they then see it and can make videos in it).
    AddMember {
        #[arg(long)]
        project: uuid::Uuid,
        #[arg(long)]
        email: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum ProviderAction {
    /// Add an account; the key (TAKES_PROVIDER_KEY or one line on stdin) is sealed before it is stored.
    Add {
        /// revana or kie
        #[arg(long)]
        provider: String,
        #[arg(long)]
        label: String,
        #[arg(long)]
        base_url: String,
        /// An account option, NAME=VALUE (usd_per_credit, upload_base, download_hosts=a.com,b.com, hold_margin,
        /// drift_tolerance_usd); repeat for more
        #[arg(long = "option", value_name = "NAME=VALUE")]
        option: Vec<String>,
    },
    /// Change an account's options or limits.
    Set {
        #[arg(long)]
        label: String,
        #[arg(long = "option", value_name = "NAME=VALUE")]
        option: Vec<String>,
        /// Requests the account may have at the provider at once
        #[arg(long)]
        max_in_flight: Option<i32>,
        /// New requests the account may send in any 10 s
        #[arg(long = "per-10s")]
        per_10s: Option<i32>,
    },
    /// Put in a new key (TAKES_PROVIDER_KEY or one line on stdin; never an argument). Workers use it without a restart.
    RotateKey {
        #[arg(long)]
        label: String,
    },
    /// Switch an account off: no new requests; what it was sent still finishes.
    Disable {
        #[arg(long)]
        label: String,
    },
    /// Switch an account on again.
    Enable {
        #[arg(long)]
        label: String,
    },
    /// Every account with the last four characters of its key, what it has in flight and its last fault.
    List,
    /// Ask the provider for the account's balance (USD).
    Balance {
        #[arg(long)]
        label: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum PriceAction {
    /// Set the price of a model on a provider.
    Set {
        #[arg(long)]
        provider: String,
        #[arg(long)]
        model: String,
        /// USD per output second for one resolution, for example 480p=0.05; give one for each resolution of the model.
        /// For a picture model: USD per picture for one size (--per-image 1K=0.02)
        #[arg(long = "per-second", alias = "per-image", value_name = "RESOLUTION=USD")]
        per_second: Vec<String>,
        /// USD per second of input video for one resolution, for example 480p=0.06; give one for each resolution of
        /// the model, or none (the output price then applies to input video too). For a picture model: USD per input
        /// picture for one size (--input-image 1K=0.0072), or none (input pictures then cost nothing)
        #[arg(long = "video-input", alias = "input-image", value_name = "RESOLUTION=USD")]
        video_input: Vec<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum RouteAction {
    /// Send a model to the account with this label (it goes first in the model's list).
    Set {
        #[arg(long)]
        model: String,
        #[arg(long)]
        account: String,
    },
    /// Put the account last in the model's list: the fallback when the ones before it are busy.
    Add {
        #[arg(long)]
        model: String,
        #[arg(long)]
        account: String,
    },
    /// Switch the account off in the model's list (it stays listed).
    Disable {
        #[arg(long)]
        model: String,
        #[arg(long)]
        account: String,
    },
    /// The model's list in order.
    List {
        #[arg(long)]
        model: String,
    },
}

fn parse_role(text: &str) -> Result<Role, String> {
    Role::parse(text).ok_or_else(|| "the role must be editor, manager or admin".to_string())
}

/// The password: `from_env` when it is set and not empty, else the first line of `input`.
pub fn read_password(from_env: Option<String>, input: &mut dyn BufRead) -> Result<String, String> {
    read_secret("TAKES_ADMIN_PASSWORD", from_env, input)
}

/// A secret that is never an argument: `from_env` (the value of `variable`) when it is set and not empty, else the
/// first line of `input`. The error names the variable, never a value.
pub fn read_secret(variable: &str, from_env: Option<String>, input: &mut dyn BufRead) -> Result<String, String> {
    if let Some(p) = from_env.filter(|p| !p.is_empty()) {
        return Ok(p);
    }
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| format!("could not read the secret: {e}"))?;
    let line = line.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return Err(format!("nothing to read: set {variable} or send one line on stdin"));
    }
    Ok(line.to_string())
}

/// The variable the command's secret comes from; `None` for a command that needs none.
pub fn secret_variable(command: &Command) -> Option<&'static str> {
    match command {
        Command::Admin { .. } => Some("TAKES_ADMIN_PASSWORD"),
        Command::Provider { action: ProviderAction::Add { .. } | ProviderAction::RotateKey { .. } } => Some("TAKES_PROVIDER_KEY"),
        _ => None,
    }
}

/// "480p=0.05" pairs into (resolution, USD per second); used by `--per-second` and `--video-input`.
fn parse_prices(items: &[String]) -> Result<Vec<(String, f64)>, String> {
    items
        .iter()
        .map(|item| {
            let (res, usd) = item.split_once('=').ok_or_else(|| format!("\"{item}\" is not RESOLUTION=USD, for example 480p=0.05"))?;
            let usd = usd.trim().parse::<f64>().map_err(|_| format!("\"{item}\" has no number after ="))?;
            Ok((res.trim().to_string(), usd))
        })
        .collect()
}

/// "team limit per day", "limit per month for everyone", "limit per day for a@x".
fn limit_words(scope: Scope, email: Option<&str>, period: Period) -> String {
    match (scope, email) {
        (Scope::Team, _) => format!("team limit per {period}"),
        (Scope::User, None) => format!("limit per {period} for everyone"),
        (Scope::User, Some(e)) => format!("limit per {period} for {}", e.trim()),
    }
}

async fn budget(db: &sqlx::PgPool, action: BudgetAction) -> Result<String, String> {
    match action {
        BudgetAction::Set { scope, email, period, usd } => admin::set_budget(db, scope, email.as_deref(), period, usd)
            .await
            .map(|_| format!("{} set", limit_words(scope, email.as_deref(), period)))
            .map_err(|e| e.message),
        BudgetAction::Clear { scope, email, period } => match admin::clear_budget(db, scope, email.as_deref(), period).await {
            Ok(true) => Ok(format!("{} cleared", limit_words(scope, email.as_deref(), period))),
            Ok(false) => Ok(format!("there was no {}", limit_words(scope, email.as_deref(), period))),
            Err(e) => Err(e.message),
        },
        BudgetAction::List => admin::list_budgets(db)
            .await
            .map(|lines| if lines.is_empty() { "no limits are set".to_string() } else { lines.join("\n") })
            .map_err(|e| e.message),
    }
}

/// The `provider` commands. Only `add` and `rotate-key` read a key (from `password`); no line printed holds one.
async fn provider(db: &sqlx::PgPool, cfg: &Config, action: ProviderAction, password: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    match action {
        ProviderAction::Add { provider, label, base_url, option } => {
            let options = admin::parse_options(&option)?;
            let key = password()?;
            let options = serde_json::Value::Object(options.into_iter().collect());
            admin::add_provider(db, cfg, &provider, &label, &base_url, &key, &options)
                .await
                .map(|_| format!("provider account {} added", label.trim()))
                .map_err(|e| e.message)
        }
        ProviderAction::Set { label, option, max_in_flight, per_10s } => {
            let options = admin::parse_options(&option)?;
            admin::set_account(db, cfg, &label, &options, max_in_flight, per_10s).await.map(|_| format!("provider account {} changed", label.trim())).map_err(|e| e.message)
        }
        ProviderAction::RotateKey { label } => {
            let key = password()?;
            admin::rotate_key(db, cfg, &label, &key).await.map(|_| format!("the key of {} was replaced", label.trim())).map_err(|e| e.message)
        }
        ProviderAction::Disable { label } => {
            admin::enable_account(db, &label, false).await.map(|_| format!("provider account {} switched off", label.trim())).map_err(|e| e.message)
        }
        ProviderAction::Enable { label } => {
            admin::enable_account(db, &label, true).await.map(|_| format!("provider account {} switched on", label.trim())).map_err(|e| e.message)
        }
        ProviderAction::List => admin::list_accounts(db)
            .await
            .map(|lines| if lines.is_empty() { "no provider accounts".to_string() } else { lines.join("\n") })
            .map_err(|e| e.message),
        ProviderAction::Balance { label } => {
            let providers = crate::routing::Providers::new(cfg.master_key, cfg.dev);
            admin::account_balance(db, &providers, &label).await.map(|usd| format!("{}: {usd:.2} USD", label.trim())).map_err(|e| e.message)
        }
    }
}

/// `guard check`: asks the key guard to open something this server sealed. It needs no database.
async fn guard_check(cfg: &Config) -> Result<String, String> {
    match &cfg.guard {
        None => Err(crate::guard::NOT_SET_UP.to_string()),
        Some(guard) => match guard.check().await {
            Ok(()) => Ok("The key guard answers and opens what this server seals.".to_string()),
            Err(code) => Err(crate::guard::problem(&code).to_string()),
        },
    }
}

/// Runs a command that is not `serve`; returns the one line to print. `password` gives the command's secret (the
/// admin's password or the provider key); it is called only by the commands that need one.
pub async fn run(command: Command, cfg: Config, password: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    if matches!(command, Command::Dev { .. }) && !cfg.dev {
        return Err("This command only runs with TAKES_DEV=1.".to_string());
    }
    // the key guard is asked without the database: the check tells the truth before the database is up, too
    if matches!(command, Command::Guard { .. }) {
        return guard_check(&cfg).await;
    }
    let db = crate::connect(&cfg.database_url).await?;
    let result = match command {
        Command::Serve => Err("serve is not run here".to_string()),
        Command::Migrate => Ok("migrated".to_string()),
        Command::Admin { action: AdminAction::Create { email, name } } => {
            let password = password()?;
            admin::create_user(&db, &email, &name, Role::Admin, &password)
                .await
                .map(|_| format!("admin {} created", email.trim()))
                .map_err(|e| e.message)
        }
        Command::Project { action: ProjectAction::AddMember { project, email } } => admin::add_member(&db, project, &email)
            .await
            .map(|_| format!("{} is a member of project {project}", email.trim()))
            .map_err(|e| e.message),
        Command::Provider { action } => provider(&db, &cfg, action, password).await,
        Command::User { action: UserAction::Disable { email } } => admin::disable_user(&db, &email)
            .await
            .map(|(sessions, cancelled)| format!("{} switched off: {sessions} sessions ended, {cancelled} requests cancelled", email.trim()))
            .map_err(|e| e.message),
        Command::User { action: UserAction::Enable { email } } => {
            admin::enable_user(&db, &email).await.map(|_| format!("{} switched on", email.trim())).map_err(|e| e.message)
        }
        Command::User { action: UserAction::ResetLink { email } } => crate::http::resets::link_by_email(&db, &cfg.public_url, &email).await.map_err(|e| e.message),
        Command::Price { action: PriceAction::Set { provider, model, per_second, video_input } } => match (parse_prices(&per_second), parse_prices(&video_input)) {
            (Err(e), _) | (_, Err(e)) => Err(e),
            (Ok(prices), Ok(input)) => {
                let prices: Vec<(&str, f64)> = prices.iter().map(|(r, v)| (r.as_str(), *v)).collect();
                let input: Vec<(&str, f64)> = input.iter().map(|(r, v)| (r.as_str(), *v)).collect();
                admin::set_price(&db, &provider, &model, &prices, &input).await.map(|_| format!("price for {model} on {} set", provider.trim())).map_err(|e| e.message)
            }
        },
        Command::Route { action: RouteAction::Set { model, account } } => {
            admin::set_route(&db, &model, &account).await.map(|_| format!("{model} now goes to {}", account.trim())).map_err(|e| e.message)
        }
        Command::Route { action: RouteAction::Add { model, account } } => admin::add_route(&db, &model, &account)
            .await
            .map(|_| format!("{} is now last in the list of {model}", account.trim()))
            .map_err(|e| e.message),
        Command::Route { action: RouteAction::Disable { model, account } } => admin::disable_route(&db, &model, &account)
            .await
            .map(|_| format!("{} is switched off in the list of {model}", account.trim()))
            .map_err(|e| e.message),
        Command::Route { action: RouteAction::List { model } } => admin::list_routes(&db, &model)
            .await
            .map(|lines| if lines.is_empty() { format!("{model} has no route") } else { lines.join("\n") })
            .map_err(|e| e.message),
        Command::Budget { action } => budget(&db, action).await,
        Command::Drive { action } => crate::drive::command(&db, &cfg, action).await,
        Command::Dev { action: DevAction::SeedHistory { email, project, items } } => admin::seed_history(&db, &email, &project, items)
            .await
            .map(|n| format!("{n} generations added to {} for {}", project.trim(), email.trim()))
            .map_err(|e| e.message),
        Command::Invite { email, role, name } => admin::invite_with_name(&db, &cfg, &email, role, name.as_deref(), None).await.map_err(|e| e.message),
        Command::Guard { action: GuardAction::Check } => guard_check(&cfg).await,
    };
    db.close().await;
    result
}
