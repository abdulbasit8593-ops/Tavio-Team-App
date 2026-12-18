//! Content-addressed media store and the pure Range-aware answer function.

pub mod loopback;
pub mod picture;
pub mod range;
pub mod respond;
pub mod store;
pub mod thumb;

pub use loopback::{
    serve_loopback, serve_loopback_resolving, serve_loopback_resolving_with_chunk, serve_loopback_with_chunk, post_body, serve_loopback_with_post, Loopback, PostHandler,
    StoreResolver, POST_MAX,
};
pub use picture::{picture_size, picture_size_of, small_picture, small_picture_of, PictureError, SmallPicture};
pub use range::{parse_range, RangeSpec};
pub use respond::{read_body, respond, Body, MediaRequest, MediaResponse, MEDIA_CHUNK, NO_CHUNK_LIMIT};
pub use store::{Fetcher, Miss, Store, FILL_WAIT, IN_USE};
pub use thumb::thumbhash_of;
