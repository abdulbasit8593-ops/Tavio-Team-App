//! The testable heart of the app shell: start-up settings, the `media` scheme answer and the bench report.

pub mod claude;
pub mod config;
pub mod core;
pub mod door;
pub mod door_work;
pub mod download;
pub mod drive;
pub mod drain;
pub mod fetch;
pub mod flow;
pub mod generate;
pub mod google;
pub mod host;
pub mod intake;
pub mod keychain;
pub mod library;
pub mod manage;
pub mod manage_models;
pub mod oversight;
pub mod password;
pub mod poster;
pub mod remote;
pub mod report;
pub mod scheme;
pub mod sharing;
pub mod sim;
pub mod sync;
pub mod takes_signin;
pub mod update_deadline;
pub mod work;

pub use config::{default_server, parse_config, Config, Mode};
pub use core::{Core, READERS};
pub use download::safe_folder_name;
pub use drain::DrainReport;
pub use fetch::{media_fetcher, media_fetcher_with, MEDIA_CACHE_BYTES};
pub use sync::{Link, SyncEngine, SyncTiming, POSTER_BATCH};
pub use takes_core::manifest::ModelView;
pub use host::{AuthState, Event, Host, SIGN_IN_FIRST};
pub use keychain::{Keychain, MemoryKeychain, OsKeychain};
pub use remote::{
    account_dir, check_server_url, parse_invite_link, parse_reset_link, Gate, HttpGate, HttpRemote, Remote, RemoteError,
};
pub use generate::{placeholder_size, GenerateRequest, Generated, RefPick, DEFAULT_CAPS};
pub use intake::{percent_decode, RefResult, MAX_REF_BYTES, THUMB_SIDE};
pub use scheme::{answer_scheme, answer_scheme_of, scheme_base, SCHEME_CHUNK};
pub use work::{PosterMade, PosterWanted};
