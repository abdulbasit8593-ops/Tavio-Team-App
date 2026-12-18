//! `takes-flow-models`
//!
//! Prints, as one JSON object, what the Rust code believes Google Flow can make (`takes_providers::flow::table_json`:
//! `{models, twins}`), in the shape of the helper's own `GET /api/models`. `tools/dev/flow-models-check.mjs` compares
//! it with the helper's own tables (`flow/helper/tavio/models.py`). It calls nothing.

fn main() {
    println!("{}", takes_providers::flow::table_json());
}
