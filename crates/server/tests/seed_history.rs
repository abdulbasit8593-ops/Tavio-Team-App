mod common;

use std::time::Duration;

use common::*;
use takes_server::cli::{run, Command, DevAction};

fn seed(email: &str, project: &str, items: u32) -> Command {
    Command::Dev { action: DevAction::SeedHistory { email: email.into(), project: project.into(), items } }
}

#[tokio::test]
async fn seed_history_adds_done_generations_that_share_the_newest_results() {
    let mut t = app().await;
    t.with_standin(200).await;
    t.start_workers();
    let a = t.editor("ann").await;
    let b = t.editor("bo").await;
    let p = t.project(&a, "Real").await;
    let (_, g) = t.submit(&a, &p, "a cat").await;
    let real = g["id"].as_str().expect("an id").to_string();
    t.wait_state(&real, 2, Duration::from_secs(30)).await;
    let cfg = (*t.state.cfg).clone();

    let line = run(seed(&a.email, "Speed proof", 250), cfg.clone(), || unreachable!()).await.unwrap();
    assert_eq!(line, "250 generations added to Speed proof for ann@test.local");

    // one new project, ann is its only member, and the generations are hers and done
    let project: uuid::Uuid = sqlx::query_scalar("SELECT id FROM projects WHERE name = 'Speed proof'").fetch_one(&t.db).await.unwrap();
    let members: Vec<uuid::Uuid> = sqlx::query_scalar("SELECT user_id FROM project_members WHERE project_id = $1").bind(project).fetch_all(&t.db).await.unwrap();
    assert_eq!(members, vec![a.id]);
    let (n, owners, states, distinct_short, oldest_days, newest_days): (i64, i64, i64, i64, f64, f64) = sqlx::query_as(
        "SELECT count(*), count(DISTINCT user_id) FILTER (WHERE user_id = $2), count(*) FILTER (WHERE state = 2), count(DISTINCT short_id),
                (extract(epoch FROM now() - min(created_at)) / 86400)::float8, (extract(epoch FROM now() - max(created_at)) / 86400)::float8
         FROM generations WHERE project_id = $1",
    )
    .bind(project)
    .bind(a.id)
    .fetch_one(&t.db)
    .await
    .unwrap();
    assert_eq!((n, states, distinct_short), (250, 250, 250));
    assert_eq!(owners, 1);
    assert!((399.0..=401.0).contains(&oldest_days) && (0.0..3.0).contains(&newest_days), "{oldest_days} {newest_days}");

    // every new generation has the outputs of the real one: same hashes and paths, one row per (kind, ord)
    let real_outputs: i64 = sqlx::query_scalar("SELECT count(*) FROM outputs WHERE generation_id = $1::uuid").bind(&real).fetch_one(&t.db).await.unwrap();
    assert!(real_outputs >= 4, "the stand-in's result has an original, proxy, preview and poster");
    let (with_outputs, rows, same): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(DISTINCT g.id), count(*), count(*) FILTER (WHERE (o.kind, o.ord, o.hash, o.path) IN (SELECT kind, ord, hash, path FROM outputs WHERE generation_id = $2::uuid))
         FROM generations g JOIN outputs o ON o.generation_id = g.id WHERE g.project_id = $1",
    )
    .bind(project)
    .bind(&real)
    .fetch_one(&t.db)
    .await
    .unwrap();
    assert_eq!((with_outputs, rows, same), (250, 250 * real_outputs, 250 * real_outputs));

    // the editor sees them through the feed; another editor sees none of them
    let (_, feed) = t.get(Some(&a.token), "/v1/changes?after=0&limit=2000").await;
    assert_eq!(feed["generations"].as_array().map(Vec::len), Some(251), "{feed}");
    let (_, other) = t.get(Some(&b.token), "/v1/changes?after=0&limit=2000").await;
    assert_eq!(other["generations"].as_array().map(Vec::len), Some(0));

    // running it again uses the same project
    run(seed(&a.email, "speed PROOF", 5), cfg, || unreachable!()).await.unwrap();
    let projects: i64 = sqlx::query_scalar("SELECT count(*) FROM projects WHERE lower(name) = 'speed proof'").fetch_one(&t.db).await.unwrap();
    assert_eq!(projects, 1);
}

#[tokio::test]
async fn seed_history_refuses_without_dev_mode_without_a_result_and_for_strangers() {
    let t = app().await;
    let a = t.editor("ann").await;
    let mut cfg = (*t.state.cfg).clone();
    assert_eq!(run(seed(&a.email, "P", 5), cfg.clone(), || unreachable!()).await.unwrap_err(), "There is no finished video to copy yet. Make one first.");
    assert_eq!(run(seed("nobody@test.local", "P", 5), cfg.clone(), || unreachable!()).await.unwrap_err(), "There is no account with that email.");
    assert_eq!(run(seed(&a.email, "P", 0), cfg.clone(), || unreachable!()).await.unwrap_err(), "Give a number of items above 0.");
    cfg.dev = false;
    assert_eq!(run(seed(&a.email, "P", 5), cfg, || unreachable!()).await.unwrap_err(), "This command only runs with TAKES_DEV=1.");
    let none: i64 = sqlx::query_scalar("SELECT count(*) FROM projects").fetch_one(&t.db).await.unwrap();
    assert_eq!(none, 0, "a refused run leaves nothing behind");
}
