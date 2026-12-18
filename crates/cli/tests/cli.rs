//! The `takes` command line, run as a program against a test server with `TAKES_SERVER` + `TAKES_TOKEN`: its replies,
//! its exit codes (0 done, 1 an error, 2 a wait that ran out of time), manifests sent once and only once, retry and
//! cancel, pull, contact sheets, the cost report, and errors that are one line saying the fix.

mod common;

use std::collections::HashSet;
use std::path::PathBuf;

use common::*;
use takes_server::auth::Role;

fn json_of(out: &Out) -> Value {
    serde_json::from_str(out.ok().trim()).unwrap_or_else(|e| panic!("JSON ({e}): {out:#?}"))
}

/// No key of the answer names a provider, a cost, a price or an amount of money.
fn assert_no_money(v: &Value) {
    for key in takes_core::wire::all_keys(v) {
        for bad in takes_core::wire::FORBIDDEN_KEYS.iter().chain(["usd", "spent", "held", "est_"].iter()) {
            assert!(!key.contains(bad), "the key {key} contains {bad}: {v}");
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_projects_models_and_reference_files() {
    let k = Takes::new().await;
    let a = k.t.editor("ann").await;
    let m = k.t.user("mia", Role::Manager).await;
    let (agent, _) = agent_token(&k.t, &a).await;

    assert_eq!(k.run(&a.token, &["status"]).await.ok(), format!("user={} role=editor actor=human running=0 queued=0 token=TAKES_TOKEN\n", a.email));
    assert_eq!(k.run(&agent, &["status"]).await.ok(), format!("user={} role=editor actor=agent running=0 queued=0 token=TAKES_TOKEN\n", a.email));
    // money only with a manager's token
    assert_eq!(
        k.run(&m.token, &["status"]).await.ok(),
        format!("user={} role=manager actor=human running=0 queued=0 today=$0.00 month=$0.00 held=$0.00 token=TAKES_TOKEN\n", m.email)
    );
    // --json is the server's answer, before or after the command
    for args in [["--json", "status"], ["status", "--json"]] {
        let v = json_of(&k.run(&agent, &args).await);
        assert_eq!((v["role"].as_str(), v["actor"].as_str(), v["queued"].as_i64()), (Some("editor"), Some("agent"), Some(0)), "{v}");
        assert_no_money(&v);
    }

    // projects: the same name again answers the same project
    assert_eq!(k.run(&agent, &["project", "new", "CAMPAIGN WK 45"]).await.ok(), "p10  CAMPAIGN WK 45\n");
    assert_eq!(k.run(&agent, &["project", "new", "campaign wk 45"]).await.ok(), "p10  CAMPAIGN WK 45 (already there)\n");
    assert_eq!(k.run(&agent, &["project", "ls"]).await.ok(), "p10  CAMPAIGN WK 45  videos=0  last=-\ntotal=1\n");
    let v = json_of(&k.run(&agent, &["--json", "project", "ls"]).await);
    assert_eq!((v["total"].as_i64(), v["projects"][0]["short"].as_str()), (Some(1), Some("p10")));

    // models, and one model's settings
    assert_eq!(k.run(&a.token, &["models"]).await.ok(), "seedance-2.5  Seedance 2.5  modes=text,refs,frames,edit\n");
    let out = k.run(&a.token, &["models", "seedance-2.5"]).await;
    let text = out.ok();
    assert!(text.starts_with("seedance-2.5  Seedance 2.5  prompt up to 20480 characters\n"), "{text}");
    for line in [
        "mode frames: start (up to 1, required), end (up to 1)",
        "mode text: no files",
        "duration: 4-30 or auto, default 10",
        "resolution: 480p 720p, default \"480p\"",
    ] {
        assert!(text.lines().any(|l| l == line), "{line:?} in {text}");
    }
    assert!(text.lines().any(|l| l.starts_with("ratio (aspect_ratio): auto 9:16 16:9")), "{text}");
    assert_eq!(k.run(&a.token, &["models", "nope"]).await.error(), "No model nope on this server. See: takes models");

    // reference files: put on the server once, then only claimed
    k.write("frames/hero.png", png(64, 64));
    let out = k.run(&agent, &["ref", "add", "frames/hero.png"]).await;
    let first = out.ok().to_string();
    assert!(first.starts_with('r') && first.ends_with(" hero.png (uploaded)\n") && first.len() == "r123456 hero.png (uploaded)\n".len(), "{first}");
    let again = k.run(&agent, &["ref", "add", "frames/hero.png"]).await;
    assert_eq!(again.ok(), first.replace(" (uploaded)", ""));
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM ref_files").await, 1);
    // a file that is not there: its own line on stderr, exit 1, the good ones still done
    let out = k.run(&agent, &["ref", "add", "frames/hero.png", "frames/nope.png"]).await;
    assert_eq!(out.code, 1);
    assert_eq!(out.out, first.replace(" (uploaded)", ""));
    assert!(out.err.starts_with("error: ") && out.err.contains("nope.png: no such file. Check the path") && out.err.lines().count() == 1, "{out:#?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ls_and_show() {
    let k = Takes::new().await;
    let a = k.t.editor("ann").await;
    let p = k.t.project(&a, "Drops").await;
    send_batch(&k.t, &a.token, &p, "hooks", &[row("B012-a", "The dog lies down."), row("B013-a", "Push in on the jar."), row("B014-a", "She smiles.")]).await;
    fail_row(&k.t, id_of(&k.t.db, "b10", "B013-a").await, "provider_error").await;

    assert_eq!(
        k.run(&a.token, &["ls", "-b", "b10"]).await.ok(),
        "g100  B012-a  queued\ng101  B013-a  failed  provider_error: error\ng102  B014-a  queued\ntotal=3 shown=3\n"
    );
    // pages: the footer says how to get the next one
    assert_eq!(
        k.run(&a.token, &["ls", "-b", "B10", "--limit", "2"]).await.ok(),
        "g100  B012-a  queued\ng101  B013-a  failed  provider_error: error\ntotal=3 shown=2 next=g101 (--after g101)\n"
    );
    assert_eq!(k.run(&a.token, &["ls", "-b", "b10", "--after", "G101"]).await.ok(), "g102  B014-a  queued\ntotal=3 shown=1\n");
    // filters, and --fields as tab-separated columns
    assert_eq!(
        k.run(&a.token, &["ls", "-b", "b10", "--state", "fail", "--fields", "short,key,state,error_code"]).await.ok(),
        "g101\tB013-a\tfailed\tprovider_error\ntotal=1 shown=1\n"
    );
    assert_eq!(k.run(&a.token, &["ls", "--key", "B014-a"]).await.ok(), "g102  B014-a  queued\ntotal=1 shown=1\n");
    for project in ["p10", "Drops", "drops", p.as_str()] {
        let out = k.run(&a.token, &["ls", "-p", project]).await;
        assert!(out.ok().ends_with("total=3 shown=3\n"), "{project}: {out:#?}");
    }
    // --json is the server's own answer
    let v = json_of(&k.run(&a.token, &["--json", "ls", "-b", "b10"]).await);
    let (_, direct) = k.t.get(Some(&a.token), "/v1/generations?batch=b10&limit=50").await;
    assert_eq!(v, direct);
    assert_no_money(&v);

    let out = k.run(&a.token, &["show", "g101"]).await;
    let lines = out.lines();
    assert_eq!(lines.len(), 5, "{out:#?}");
    assert_eq!(lines[0], "g101  B013-a  failed  (batch b10, project p10, human)");
    assert!(lines[1].starts_with("model=seedance-2.5 mode=text ") && lines[1].ends_with(" size=480x854"), "{}", lines[1]);
    for setting in ["duration=5", "ratio=9:16", "resolution=480p", "sound=true"] {
        assert!(lines[1].split(' ').any(|w| w == setting), "{setting} in {}", lines[1]);
    }
    assert_eq!(lines[2], "prompt: Push in on the jar.");
    assert_eq!(lines[3], "error: provider_error: error");
    assert!(lines[4].starts_with("made: ") && lines[4].ends_with(" UTC  files on the server: none yet"), "{}", lines[4]);
    assert_eq!(k.run(&a.token, &["show", "G101", "--fields", "short_id,state_name,key,batch"]).await.ok(), "g101\tfailed\tB013-a\tb10\n");
    let v = json_of(&k.run(&a.token, &["show", "g101", "--json"]).await);
    assert_eq!((v["short_id"].as_str(), v["error_code"].as_str()), (Some("g101"), Some("provider_error")));
    assert_no_money(&v);

    // what is not there, or not yours
    assert_eq!(k.run(&a.token, &["show", "g999"]).await.error(), "No video g999 of yours. See: takes ls -b <batch>");
    assert_eq!(k.run(&a.token, &["ls", "-b", "b99"]).await.error(), "No batch b99 of yours. See: takes ls");
    assert_eq!(
        k.run(&a.token, &["ls", "-p", "nope"]).await.error(),
        "No project \"nope\" of yours. See: takes project ls (or make it: takes project new \"nope\")"
    );
    let b = k.t.editor("bo").await;
    assert_eq!(k.run(&b.token, &["show", "g101"]).await.error(), "No video g101 of yours. See: takes ls -b <batch>");
    assert_eq!(k.run(&b.token, &["ls"]).await.ok(), "total=0 shown=0\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_manifest_sent_twice_is_sent_once_and_wait_says_when_it_is_done() {
    let mut k = Takes::new().await;
    let a = k.t.editor("ann").await;
    let (agent, _) = agent_token(&k.t, &a).await;
    k.t.project(&a, "Drops").await;
    k.write("frames/B012.png", png(72, 128));
    k.write("refs/woman.png", png(80, 80));
    k.write(
        "shots.jsonl",
        "{\"batch\": \"wk45-brolls\", \"duration\": 5, \"ratio\": \"9:16\"}\n\
         {\"key\": \"B012-a\", \"prompt\": \"The dog lies down slowly on the rug.\", \"start\": \"frames/B012.png\"}\n\
         {\"key\": \"B013-a\", \"prompt\": \"Slow push in on the jar.\"}\n\
         {\"key\": \"B014-a\", \"prompt\": \"The woman in @Image1 smiles.\", \"images\": [\"refs/woman.png\"]}\n",
    );

    // a dry run sends nothing, but puts the files on the server
    assert_eq!(k.run(&agent, &["submit", "-p", "p10", "-f", "shots.jsonl", "--dry-run"]).await.ok(), "dry-run (new batch) n=3 ok=3 rejected=0\n");
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM generations").await, 0);
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM batches").await, 0);
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM ref_files").await, 2);

    // sent: one batch named by the manifest, the rows marked as the agent's
    assert_eq!(k.run(&agent, &["submit", "-p", "p10", "-f", "shots.jsonl"]).await.ok(), "b10 n=3 ok=3 rejected=0\n");
    let (name, actor): (String, String) = sqlx::query_as("SELECT name, actor FROM batches").fetch_one(&k.t.db).await.unwrap();
    assert_eq!((name.as_str(), actor.as_str()), ("wk45-brolls", "agent"));
    let rows: Vec<(String, String, String)> =
        sqlx::query_as("SELECT row_key, mode, actor FROM generations ORDER BY short_id").fetch_all(&k.t.db).await.unwrap();
    assert_eq!(
        rows,
        [("B012-a", "frames", "agent"), ("B013-a", "text", "agent"), ("B014-a", "refs", "agent")].map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()))
    );
    // the same command again (after an interruption, say): nothing is sent twice
    assert_eq!(k.run(&agent, &["submit", "-p", "p10", "-f", "shots.jsonl"]).await.ok(), "b10 n=3 ok=3 new=0 rejected=0\n");
    assert_eq!(k.run(&agent, &["submit", "-f", "shots.jsonl", "-p", "Drops", "--dry-run"]).await.ok(), "dry-run b10 n=3 ok=3 new=0 rejected=0\n");
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM generations").await, 3);
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM usage_ledger WHERE kind = 'hold'").await, 3);
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM ref_files").await, 2);

    // nothing runs yet: the wait runs out of time and says so with exit 2
    let out = k.run(&agent, &["wait", "b10", "--timeout", "1"]).await;
    assert_eq!((out.code, out.out.as_str(), out.err.as_str()), (2, "b10 done=0 fail=0 running=0 queued=3\n", ""), "{out:#?}");
    // the workers make them; the wait ends with exit 0
    k.t.start_workers();
    let out = k.run(&agent, &["wait", "b10", "--timeout", "300"]).await;
    assert_eq!((out.code, out.out.as_str()), (0, "b10 done=3 fail=0 running=0\n"), "{out:#?}");
    let v = json_of(&k.run(&agent, &["--json", "wait", "B10"]).await);
    assert_eq!((v["finished"].as_bool(), v["done"].as_i64(), v["batch"].as_str()), (Some(true), Some(3), Some("b10")), "{v}");
    assert_no_money(&v);
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM generations").await, 3);

    // a manager's token shows the estimate and what was spent
    let m = k.t.user("mia", Role::Manager).await;
    k.t.project(&m, "Money").await;
    k.write("money.jsonl", text_manifest("money", "M", 1));
    let out = k.run(&m.token, &["submit", "-p", "Money", "-f", "money.jsonl"]).await;
    let reply = out.ok().to_string();
    let mb = batch_of(&reply);
    assert_eq!(reply, format!("{mb} n=1 est=$0.45 ok=1 rejected=0\n"));
    let out = k.run(&m.token, &["wait", &mb, "--timeout", "300"]).await;
    assert_eq!((out.code, out.out.clone()), (0, format!("{mb} done=1 fail=0 running=0 spent=$0.45\n")), "{out:#?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_rows_go_to_the_tsv_and_a_long_manifest_goes_in_parts_of_200() {
    let k = Takes::with(|c| c.max_active_per_user = 200).await;
    let a = k.t.editor("ann").await;
    k.t.project(&a, "Drops").await;
    k.write("frames/ok.png", png(64, 64));
    k.write(
        "bad.jsonl",
        "{\"key\": \"C1\", \"prompt\": \"x\", \"start\": \"frames/missing.png\"}\n\
         {\"key\": \"C2\", \"prompt\": \"x\", \"colour\": \"red\"}\n\
         {\"key\": \"C3\", \"prompt\": \"fine\", \"start\": \"frames/ok.png\"}\n\
         {\"key\": \"C3\", \"prompt\": \"the same key\"}\n\
         {\"key\": \"C4\", \"prompt\": \"   \"}\n",
    );
    let tsv = k.abs("bad.rejected.tsv");
    let out = k.run(&a.token, &["submit", "-p", "p10", "-f", "bad.jsonl"]).await;
    let lines = out.lines();
    assert_eq!(out.code, 0, "{out:#?}");
    assert_eq!(lines[0], format!("b10 n=5 ok=1 rejected=4 -> {}", tsv.display()));
    let refused: Vec<(&str, &str)> = lines[1..]
        .iter()
        .map(|l| {
            let mut parts = l.trim_start().splitn(3, "  ");
            (parts.next().unwrap(), parts.next().unwrap())
        })
        .collect();
    assert_eq!(refused, [("C2", "bad_field"), ("C4", "prompt_empty"), ("C1", "file"), ("C3", "dup_key")], "{out:#?}");
    assert!(lines[1].contains("colour is not a setting of seedance-2.5. Settings: duration, ratio"), "{}", lines[1]);
    assert!(lines[3].contains("missing.png: no such file"), "{}", lines[3]);
    let text = std::fs::read_to_string(&tsv).expect("the rejected rows' file");
    let file_rows: Vec<&str> = text.lines().collect();
    assert_eq!(file_rows[0], "key\tcode\tmessage");
    assert_eq!(file_rows.len(), 5);
    assert!(file_rows[1].starts_with("C2\tbad_field\tcolour is not a setting") && file_rows[4].starts_with("C3\tdup_key\t"), "{text}");
    let keys: Vec<String> = sqlx::query_scalar("SELECT row_key FROM generations").fetch_all(&k.t.db).await.unwrap();
    assert_eq!(keys, ["C3"]);
    // the manifest fixed and sent again: only the new row is sent, and the old file is gone
    k.write("bad.jsonl", "{\"key\": \"C3\", \"prompt\": \"fine\", \"start\": \"frames/ok.png\"}\n{\"key\": \"C5\", \"prompt\": \"fixed\"}\n");
    assert_eq!(k.run(&a.token, &["submit", "-p", "p10", "-f", "bad.jsonl"]).await.ok(), "b10 n=2 ok=2 new=1 rejected=0\n");
    assert!(!tsv.exists());
    // without a "batch" line the batch is named after the file; --name sends the same rows as a batch of that name
    let name: String = sqlx::query_scalar("SELECT name FROM batches WHERE short_id = 'b10'").fetch_one(&k.t.db).await.unwrap();
    assert_eq!(name, "bad");
    let out = k.run(&a.token, &["submit", "-p", "p10", "-f", "bad.jsonl", "--name", "bad again"]).await;
    let other = batch_of(out.ok());
    assert!(other != "b10" && out.ok() == format!("{other} n=2 ok=2 rejected=0\n"), "{out:#?}");
    let name: String = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT name FROM batches WHERE short_id = '{other}'"))).fetch_one(&k.t.db).await.unwrap();
    assert_eq!(name, "bad again");

    // 201 rows go as a part of 200 and a part of 1 into one batch. A dry run checks the limits per part (fast-mode
    // decision): with room for 200 in the making, both parts pass on their own...
    let b = k.t.editor("bo").await;
    k.t.project(&b, "Many").await;
    k.write("many.jsonl", text_manifest("many", "r", 201));
    assert_eq!(k.run(&b.token, &["submit", "-p", "Many", "-f", "many.jsonl", "--dry-run"]).await.ok(), "dry-run (new batch) n=201 ok=201 rejected=0\n");
    // ...while the real run stops at the limit with the 201st row
    let out = k.run(&b.token, &["submit", "-p", "Many", "-f", "many.jsonl"]).await;
    let reply = out.ok().to_string();
    let bb = batch_of(&reply);
    assert_eq!(
        reply,
        format!(
            "{bb} n=201 ok=200 rejected=1 -> {}\n  r201  too_many_active  You have too many videos in the making. Wait for some to finish.\n",
            k.abs("many.rejected.tsv").display()
        )
    );
    let in_batch = count(&k.t.db, &format!("SELECT count(*) FROM generations g JOIN batches x ON x.id = g.batch_id WHERE x.short_id = '{bb}'")).await;
    assert_eq!(in_batch, 200);
    assert_eq!(count(&k.t.db, &format!("SELECT count(*) FROM batches WHERE user_id = '{}'", b.id)).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retry_and_cancel() {
    let k = Takes::new().await;
    let a = k.t.editor("ann").await;
    k.t.project(&a, "Drops").await;
    k.write("hooks.jsonl", text_manifest("hooks", "k", 5));
    assert_eq!(k.run(&a.token, &["submit", "-p", "p10", "-f", "hooks.jsonl"]).await.ok(), "b10 n=5 ok=5 rejected=0\n");
    // nothing finished yet: no sheet, nothing to pull
    assert_eq!(k.run(&a.token, &["sheet", "b10"]).await.ok(), "b10 has no finished videos yet (takes wait b10)\n");
    assert_eq!(k.run(&a.token, &["pull", "b10", "--to", "videos"]).await.ok(), format!("0 files -> {}\n", k.abs("videos").display()));
    fail_row(&k.t, id_of(&k.t.db, "b10", "k1").await, "provider_error").await;
    fail_row(&k.t, id_of(&k.t.db, "b10", "k2").await, "timeout").await;

    // the failed rows as a new batch; the same call again sends nothing twice
    let out = k.run(&a.token, &["retry", "b10", "--failed"]).await;
    let reply = out.ok().to_string();
    let child = batch_of(&reply);
    assert_eq!(reply, format!("{child} n=2 ok=2 rejected=0\n"));
    assert_eq!(k.run(&a.token, &["retry", "B10", "--failed"]).await.ok(), format!("{child} n=2 ok=2 new=0 rejected=0\n"));
    let keys: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT g.row_key FROM generations g JOIN batches x ON x.id = g.batch_id WHERE x.short_id = '{child}' ORDER BY g.short_id"
    )))
    .fetch_all(&k.t.db)
    .await
    .unwrap();
    assert_eq!(keys, ["k1", "k2"]);
    // with changed settings: a batch of their own
    let out = k.run(&a.token, &["retry", "b10", "--failed", "--set", "duration=6", "--set", "ratio=16:9"]).await;
    let reply = out.ok().to_string();
    let changed = batch_of(&reply);
    assert!(changed != child && reply == format!("{changed} n=2 ok=2 rejected=0\n"), "{reply}");
    let params: Vec<(Value, Value)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT g.params->'duration', g.params->'aspect_ratio' FROM generations g JOIN batches x ON x.id = g.batch_id WHERE x.short_id = '{changed}'"
    )))
    .fetch_all(&k.t.db)
    .await
    .unwrap();
    assert_eq!(params, [(json!(6), json!("16:9")), (json!(6), json!("16:9"))]);
    let v = json_of(&k.run(&a.token, &["--json", "retry", "b10", "--failed"]).await);
    assert_eq!((v["batch"].as_str(), v["new"].as_i64()), (Some(child.as_str()), Some(0)));
    assert_no_money(&v);
    // what a retry needs
    assert_eq!(k.run(&a.token, &["retry", "b10"]).await.error(), "Say which rows to send again: takes retry b10 --failed [--set duration=6]");
    assert_eq!(k.run(&a.token, &["retry", "b10", "--failed", "--set", "nonsense"]).await.error(), "--set takes key=value, e.g. --set duration=6 (not \"nonsense\")");
    let e = k.run(&a.token, &["retry", "b10", "--failed", "--set", "colour=red"]).await;
    let line = e.error();
    assert!(line.starts_with("colour is not a setting. Settings: ") && line.ends_with(" (bad_set)"), "{line}");
    assert_eq!(k.run(&a.token, &["retry", &child, "--failed"]).await.ok(), format!("{child} has no failed videos\n"));
    assert_eq!(k.run(&a.token, &["retry", "b99", "--failed"]).await.error(), "No batch b99 of yours. See: takes ls");

    // cancel: a batch's queued videos, or one video; those already sent run on
    assert_eq!(k.run(&a.token, &["cancel", &child]).await.ok(), format!("{child} cancelled=2 left=0\n"));
    mark_sent(&k.t, id_of(&k.t.db, "b10", "k3").await).await;
    assert_eq!(k.run(&a.token, &["cancel", "g102"]).await.error(), "g102: This video is already being made. It cannot be stopped now.");
    assert_eq!(k.run(&a.token, &["cancel", "g100"]).await.error(), "g100: This video is already over.");
    assert_eq!(k.run(&a.token, &["cancel", "G103"]).await.ok(), "g103 cancelled\n");
    // an id: a batch's if it is one, else a video's
    let k5 = id_of(&k.t.db, "b10", "k5").await;
    assert_eq!(k.run(&a.token, &["cancel", &k5.to_string()]).await.ok(), "g104 cancelled\n");
    let b10: uuid::Uuid = sqlx::query_scalar("SELECT id FROM batches WHERE short_id = 'b10'").fetch_one(&k.t.db).await.unwrap();
    assert_eq!(k.run(&a.token, &["cancel", &b10.to_string()]).await.ok(), "b10 cancelled=0 left=1\n");
    assert_eq!(k.run(&a.token, &["cancel", "b10"]).await.ok(), "b10 cancelled=0 left=1\n");
    let v = json_of(&k.run(&a.token, &["--json", "cancel", "b10"]).await);
    assert_eq!(v, json!({"batch": "b10", "cancelled": 0, "left": 1}));
    assert_eq!(k.run(&a.token, &["cancel", "b99"]).await.error(), "No batch b99 of yours. See: takes ls");
    assert_eq!(k.run(&a.token, &["cancel", "g999"]).await.error(), "No video g999 of yours. See: takes ls -b <batch>");
    let states: Vec<(String, i16)> = sqlx::query_as("SELECT row_key, state FROM generations g JOIN batches x ON x.id = g.batch_id WHERE x.short_id = 'b10' ORDER BY g.short_id")
        .fetch_all(&k.t.db)
        .await
        .unwrap();
    assert_eq!(states, [("k1", 3), ("k2", 3), ("k3", 5), ("k4", 4), ("k5", 4)].map(|(k, s)| (k.to_string(), s)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_retry_refused_in_part_writes_its_refused_rows_beside_where_it_runs() {
    let k = Takes::new().await;
    let a = k.t.editor("ann").await;
    k.t.project(&a, "Drops").await;
    k.write("hooks.jsonl", text_manifest("hooks", "k", 2));
    assert_eq!(k.run(&a.token, &["submit", "-p", "p10", "-f", "hooks.jsonl"]).await.ok(), "b10 n=2 ok=2 rejected=0
");
    fail_row(&k.t, id_of(&k.t.db, "b10", "k1").await, "provider_error").await;
    fail_row(&k.t, id_of(&k.t.db, "b10", "k2").await, "provider_error").await;
    // room for one 5 s video today (0.45 of 0.50): the second is refused, without a figure
    takes_server::admin::set_budget(&k.t.db, takes_server::budgets::Scope::User, Some(&a.email), takes_server::budgets::Period::Day, 0.5).await.unwrap();
    let out = k.run(&a.token, &["retry", "b10", "--failed"]).await;
    let reply = out.ok().to_string();
    let child = batch_of(&reply);
    let tsv = k.abs("b10-retry.rejected.tsv");
    assert_eq!(
        reply,
        format!("{child} n=2 ok=1 rejected=1 -> {}
  k2  over_limit  You have reached your limit for today. Ask your manager.
", tsv.display())
    );
    assert_eq!(
        std::fs::read_to_string(&tsv).unwrap(),
        "key	code	message
k2	over_limit	You have reached your limit for today. Ask your manager.
"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pull_skips_what_it_has_and_never_overwrites_another_video() {
    let mut k = Takes::with(|c| c.workers = 3).await;
    k.t.start_workers();
    let a = k.t.editor("ann").await;
    k.t.project(&a, "Drops").await;
    k.write("a.jsonl", text_manifest("first", "A", 3));
    assert_eq!(k.run(&a.token, &["submit", "-p", "p10", "-f", "a.jsonl"]).await.ok(), "b10 n=3 ok=3 rejected=0\n");
    let out = k.run(&a.token, &["wait", "b10", "--timeout", "300"]).await;
    assert_eq!((out.code, out.out.as_str()), (0, "b10 done=3 fail=0 running=0\n"), "{out:#?}");

    let dir = k.abs("out");
    assert_eq!(k.run(&a.token, &["pull", "b10", "--to", "out"]).await.ok(), format!("3 files -> {}\n", dir.display()));
    let rows = rows_of_batch(&k.t.db, "b10").await;
    let mut index_lines = vec!["file\tshort\tkey\tid".to_string()];
    for (id, short, key) in &rows {
        let file = dir.join(format!("{key}.mp4"));
        let (s, _, original) = k.t.get_raw(Some(&a.token), &format!("/v1/generations/{id}/original")).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(std::fs::read(&file).expect("the pulled video"), original, "{}", file.display());
        index_lines.push(format!("{key}.mp4\t{short}\t{key}\t{id}"));
    }
    let index = || std::fs::read_to_string(dir.join("takes-pull.tsv")).expect("the pull index");
    assert_eq!(index(), index_lines.join("\n") + "\n");
    // a second pull skips what is there
    assert_eq!(k.run(&a.token, &["pull", "b10", "--to", "out"]).await.ok(), format!("0 files -> {} (3 already there)\n", dir.display()));

    // a file of the index the person changed, and a file that is not takes', are never overwritten
    k.write("out/A1.mp4", b"edited by hand");
    k.write("out/B1.mp4", b"someone else's file");
    k.write("b.jsonl", "{\"batch\": \"second\", \"duration\": 5}\n{\"key\": \"A1\", \"prompt\": \"again\"}\n{\"key\": \"B1\", \"prompt\": \"new\"}\n");
    let out = k.run(&a.token, &["submit", "-p", "p10", "-f", "b.jsonl"]).await;
    let second = batch_of(out.ok());
    let out = k.run(&a.token, &["wait", &second, "--timeout", "300"]).await;
    assert_eq!(out.code, 0, "{out:#?}");
    assert_eq!(k.run(&a.token, &["pull", &second, "--to", "out"]).await.ok(), format!("2 files -> {}\n", dir.display()));
    assert_eq!(k.run(&a.token, &["pull", "b10", "--to", "out"]).await.ok(), format!("0 files -> {} (3 already there)\n", dir.display()));
    assert_eq!(std::fs::read(dir.join("A1.mp4")).unwrap(), b"edited by hand");
    assert_eq!(std::fs::read(dir.join("B1.mp4")).unwrap(), b"someone else's file");
    let later = rows_of_batch(&k.t.db, &second).await;
    for (_, short, key) in &later {
        assert!(dir.join(format!("{key}_{short}.mp4")).is_file(), "{key}_{short}.mp4 in {:?}", std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
    }
    // a pulled file that was deleted comes back under its own name
    std::fs::remove_file(dir.join("A2.mp4")).unwrap();
    assert_eq!(k.run(&a.token, &["pull", "b10", "--to", "out"]).await.ok(), format!("1 files -> {} (2 already there)\n", dir.display()));
    assert!(dir.join("A2.mp4").is_file());
    let names: HashSet<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    let want: HashSet<String> = ["A1.mp4", "A2.mp4", "A3.mp4", "B1.mp4", "takes-pull.tsv"]
        .iter()
        .map(|s| s.to_string())
        .chain(later.iter().map(|(_, short, key)| format!("{key}_{short}.mp4")))
        .collect();
    assert_eq!(names, want, "no .part file is left and nothing else was written");
    assert_eq!(index().lines().count(), 1 + 3 + 2 + 1);
    let v = json_of(&k.run(&a.token, &["--json", "pull", "b10", "--to", "out"]).await);
    assert_eq!((v["saved"].clone(), v["already"].as_i64(), v["failed"].clone()), (json!([]), Some(3), json!([])), "{v}");
}

/// The frame boxes of a sheet of 9:16 videos (layout of `sheet.rs`: 142 x 252 frames, three to a cell, three cells to
/// a row): (x, y) of each frame of cell `i`.
fn frames_of_cell(i: u32) -> [(u32, u32); 3] {
    let (col, row) = (i % 3, i / 3);
    let (x, y) = (10 + col * (434 + 10), 33 + 10 + row * (281 + 10));
    [0, 1, 2].map(|k| (x + k * (142 + 4), y + 29))
}

/// Whether the box holds a real frame of the stand-in's colourful test picture (not the grey "no frame" box).
fn is_frame(img: &image::RgbImage, (x, y): (u32, u32)) -> bool {
    let mut colourful = 0;
    for dy in 0..12 {
        for dx in 0..12 {
            let p = img.get_pixel(x + 6 + dx * 11, y + 6 + dy * 20);
            let (lo, hi) = (p.0.iter().min().unwrap(), p.0.iter().max().unwrap());
            if hi - lo > 40 {
                colourful += 1;
            }
        }
    }
    colourful >= 15
}

/// Whether the label line above a cell has the bright pixels of its text.
fn has_label(img: &image::RgbImage, i: u32) -> bool {
    let (col, row) = (i % 3, i / 3);
    let (x, y) = (10 + col * (434 + 10), 33 + 10 + row * (281 + 10));
    (y + 2..y + 23).any(|py| (x..x + 200).any(|px| img.get_pixel(px, py).0.iter().all(|c| *c > 180)))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn contact_sheets_of_twelve_videos_three_frames_each() {
    let mut k = Takes::with(|c| c.workers = 4).await;
    k.t.start_workers();
    let a = k.t.editor("ann").await;
    k.t.project(&a, "Drops").await;
    k.write("s.jsonl", text_manifest("sheets", "s", 13));
    assert_eq!(k.run(&a.token, &["submit", "-p", "p10", "-f", "s.jsonl"]).await.ok(), "b10 n=13 ok=13 rejected=0\n");
    let out = k.run(&a.token, &["wait", "b10", "--timeout", "500"]).await;
    assert_eq!((out.code, out.out.as_str()), (0, "b10 done=13 fail=0 running=0\n"), "{out:#?}");

    // the stand-in gives every job the same video, so the 13 videos share one proxy file: each must still get its frames
    let (_, listing) = k.t.get(Some(&a.token), "/v1/generations?batch=b10&limit=50").await;
    let proxies: HashSet<String> = listing["rows"].as_array().unwrap().iter().map(|r| r["proxy"].as_str().unwrap().to_string()).collect();
    assert!(proxies.len() < 13, "the case of a shared proxy: {proxies:?}");
    let out = k.run(&a.token, &["sheet", "b10"]).await;
    let sheets: Vec<PathBuf> = out.ok().lines().map(PathBuf::from).collect();
    assert_eq!(sheets, [k.abs("takes-sheets/b10-01.jpg"), k.abs("takes-sheets/b10-02.jpg")], "{out:#?}");
    let in_folder: HashSet<String> = std::fs::read_dir(k.file("takes-sheets")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(in_folder, ["b10-01.jpg", "b10-02.jpg"].iter().map(|s| s.to_string()).collect(), "the work folder is gone");
    // the first sheet: 12 videos in 4 rows of 3, three real frames each, each labelled; the second: the 13th video
    let first = image::open(&sheets[0]).expect("a JPEG").to_rgb8();
    assert_eq!(first.dimensions(), (2 * 10 + 3 * 434 + 2 * 10, 33 + 10 + 4 * 281 + 3 * 10 + 10));
    for i in 0..12 {
        for (n, at) in frames_of_cell(i).into_iter().enumerate() {
            assert!(is_frame(&first, at), "video {} frame {n} on the first sheet", i + 1);
        }
        assert!(has_label(&first, i), "video {} has its label", i + 1);
    }
    let second = image::open(&sheets[1]).expect("a JPEG").to_rgb8();
    assert_eq!(second.dimensions(), (2 * 10 + 434, 33 + 10 + 281 + 10), "a last sheet is no wider than it needs");
    for (n, at) in frames_of_cell(0).into_iter().enumerate() {
        assert!(is_frame(&second, at), "the 13th video's frame {n}");
    }
    assert!(has_label(&second, 0));

    // another folder and size; the same names are written again, not added
    let out = k.run(&a.token, &["sheet", "b10", "--per", "5", "--to", "my sheets"]).await;
    let paths: Vec<PathBuf> = out.ok().lines().map(PathBuf::from).collect();
    assert_eq!(paths, ["b10-01.jpg", "b10-02.jpg", "b10-03.jpg"].map(|n| k.abs(&format!("my sheets/{n}"))));
    let v = json_of(&k.run(&a.token, &["--json", "sheet", "b10", "--to", "my sheets"]).await);
    assert_eq!((v["videos"].as_i64(), v["sheets"].as_array().map(Vec::len)), (Some(13), Some(2)), "{v}");

    // without ffmpeg: one line with the fix, and nothing half made
    let out = k.run_env(&a.token, &["sheet", "b10", "--to", "no ffmpeg"], &[("TAKES_FFMPEG", "D:/no/such/ffmpeg.exe")]).await;
    assert_eq!(out.error(), "ffmpeg was not found. Install it, or set TAKES_FFMPEG to the path of ffmpeg.exe.");
    assert!(!k.file("no ffmpeg").exists() || std::fs::read_dir(k.file("no ffmpeg")).unwrap().next().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cost_for_a_manager_and_refused_for_an_editor() {
    let k = Takes::new().await;
    let a = k.t.editor("ann").await;
    let m = k.t.user("mia", Role::Manager).await;
    let (a_agent, _) = agent_token(&k.t, &a).await;
    let (m_agent, _) = agent_token(&k.t, &m).await;
    let p = k.t.project(&a, "Drops").await;
    send_batch(&k.t, &a_agent, &p, "hooks", &[row("k1", "x"), row("k2", "y")]).await;
    settled(&k.t, id_of(&k.t.db, "b10", "k1").await, 0.30).await;
    settled(&k.t, id_of(&k.t.db, "b10", "k2").await, 0.20).await;

    for token in [&m.token, &m_agent] {
        let out = k.run(token, &["cost"]).await;
        let lines = out.lines();
        assert_eq!(lines.len(), 3, "{out:#?}");
        let width = a.email.len();
        assert!(lines[0].starts_with(&format!("{:width$}  videos       spent  by=user since=", "user")), "{}", lines[0]);
        let since = lines[0].rsplit("since=").next().unwrap();
        assert!(since.len() == 10 && since.as_bytes()[4] == b'-' && since.as_bytes()[7] == b'-', "{since}");
        assert_eq!(lines[1], format!("{}       2       $0.50  ann", a.email));
        assert_eq!(lines[2], format!("{:width$}       2       $0.50  held now=$0.90", "total"));
    }
    let out = k.run(&m.token, &["cost", "--by", "actor", "--since", "24h"]).await;
    let lines = out.lines();
    assert_eq!(lines[1], "agent       2       $0.50", "{out:#?}");
    let v = json_of(&k.run(&m.token, &["--json", "cost", "--by", "project", "--since", "today"]).await);
    assert_eq!((v["by"].as_str(), v["rows"][0]["key"].as_str(), v["rows"][0]["name"].as_str()), (Some("project"), Some("p10"), Some("Drops")), "{v}");
    // refused for an editor, in one line that says why
    for token in [&a.token, &a_agent] {
        assert_eq!(k.run(token, &["cost"]).await.error(), "Only a manager can see spending (this token's person is not a manager).");
    }
    assert_eq!(k.run(&m.token, &["cost", "--by", "colour"]).await.error(), "Use --by user, project, model, provider or actor. (bad_by)");
    assert_eq!(k.run(&m.token, &["cost", "--since", "soon"]).await.error(), "Use --since 7d, 24h, 4w, today, month or a date such as 2026-11-01. (bad_since)");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_error_is_one_line_that_says_the_fix() {
    let k = Takes::new().await;
    let a = k.t.editor("ann").await;
    k.t.project(&a, "Drops").await;
    let (revoked, short) = agent_token(&k.t, &a).await;
    let (s, _) = k.t.call("DELETE", &format!("/v1/agent-tokens/{short}"), Some(&a.token)).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    k.write("ok.jsonl", "{\"key\": \"k1\", \"prompt\": \"x\"}\n");
    k.write("broken.jsonl", "{\"key\": \"k1\", \"prompt\": \"x\"}\n{\"key\": \"k2\", \"prompt\": \n");
    let base = k.t.base.clone();
    let broken = k.abs("broken.jsonl");

    // usage errors: clap's sentence on one line, and where the help is
    let usage = [
        (vec!["frobnicate"], vec!["unrecognized subcommand 'frobnicate'", "See: takes help"]),
        (vec!["submit"], vec!["the following required arguments were not provided: --file <FILE>", "See: takes help submit"]),
        (vec!["ls", "--colour", "red"], vec!["unexpected argument '--colour' found", "See: takes help ls"]),
        (vec!["wait", "b10", "--timeout", "soon"], vec!["invalid value 'soon'", "See: takes help wait"]),
    ];
    for (args, words) in &usage {
        let out = k.run(&a.token, args).await;
        let line = out.error();
        for w in words {
            assert!(line.contains(w), "{args:?}: {w:?} in {line:?}");
        }
    }

    // the sign-in and the server
    let cases: Vec<(Option<&str>, Option<&str>, Vec<&str>, Vec<(&str, &str)>, String)> = vec![
        (None, None, vec!["status"], vec![], "Not signed in. Run: takes login <server> <email> (the password from TAKES_PASSWORD or one line on stdin)".into()),
        (Some(&a.token), None, vec!["status"], vec![], "TAKES_TOKEN is set but TAKES_SERVER is not. Set it to the server address.".into()),
        (Some(&a.token), Some("http://takes.example.com"), vec!["status"], vec![], "The server address must start with https://".into()),
        (Some(&revoked), Some(&base), vec!["status"], vec![], "The sign-in has ended or the token was revoked. Run: takes login <server> <email>".into()),
        (None, None, vec!["agent-token", "new"], vec![], "Not signed in. Run: takes login <server> <email> (the password from TAKES_PASSWORD or one line on stdin)".into()),
        (None, None, vec!["login", "http://takes.example.com", "ann@test.local"], vec![], "The server address must start with https://".into()),
        (None, None, vec!["login", &base, "ann@test.local"], vec![], "No password. Set TAKES_PASSWORD or give it on one line on stdin.".into()),
        (None, None, vec!["login", &base, "ann@test.local"], vec![("TAKES_PASSWORD", "wrong-password-123")], "The email or the password is not right.".into()),
    ];
    for (token, server, args, env, want) in &cases {
        let out = k.run_with(*token, *server, args, env).await;
        assert!(!out.out.contains("wrong-password-123") && !out.err.contains("wrong-password-123"), "the password was printed");
        assert_eq!(out.error(), want, "{args:?}");
    }
    // a server that does not answer
    let out = k.run_with(Some(&a.token), Some("http://127.0.0.1:9"), &["status"], &[]).await;
    let line = out.error();
    assert!(line.starts_with("Could not reach http://127.0.0.1:9 (") && line.ends_with("). Check the address and the connection, then run it again."), "{line}");

    // what the commands say
    let commands: Vec<(Vec<&str>, String)> = vec![
        (vec!["wait", "b99"], "No batch b99 of yours. See: takes ls".into()),
        (vec!["pull", "b99", "--to", "x"], "No batch b99 of yours. See: takes ls".into()),
        (vec!["sheet", "b99"], "No batch b99 of yours. See: takes ls".into()),
        (vec!["show", "g999"], "No video g999 of yours. See: takes ls -b <batch>".into()),
        (vec!["agent-token", "revoke", "t99"], "No agent token t99 of yours. See: takes agent-token ls".into()),
        (vec!["submit", "-p", "nope", "-f", "ok.jsonl"], "No project \"nope\" of yours. See: takes project ls (or make it: takes project new \"nope\")".into()),
        (vec!["submit", "-f", "ok.jsonl"], "Say which project: takes submit -p <project> -f <manifest> (see takes project ls).".into()),
        (vec!["models", "nope"], "No model nope on this server. See: takes models".into()),
        (vec!["retry", "b10"], "Say which rows to send again: takes retry b10 --failed [--set duration=6]".into()),
        (vec!["cost"], "Only a manager can see spending (this token's person is not a manager).".into()),
        (vec!["ls", "--state", "sideways"], "The state must be queued, running, active, done, failed or cancelled. (bad_state)".into()),
    ];
    for (args, want) in &commands {
        assert_eq!(k.run(&a.token, args).await.error(), want, "{args:?}");
    }
    let out = k.run(&a.token, &["submit", "-p", "p10", "-f", "broken.jsonl"]).await;
    let line = out.error();
    assert!(line.starts_with(&format!("{}: line 2 is not JSON (", broken.display())) || line.starts_with("broken.jsonl: line 2 is not JSON ("), "{line}");
    assert!(line.ends_with("). Each line is one JSON object."), "{line}");
    let out = k.run(&a.token, &["submit", "-p", "p10", "-f", "missing.jsonl"]).await;
    assert!(out.error().starts_with("Cannot read the manifest missing.jsonl: "), "{out:#?}");
    // none of that sent anything
    assert_eq!(count(&k.t.db, "SELECT count(*) FROM generations").await, 0);

    // and the exit codes of what is not an error
    for args in [vec!["--help"], vec!["help"], vec!["help", "submit"], vec!["--version"]] {
        let out = k.run(&a.token, &args).await;
        assert_eq!(out.code, 0, "{args:?}: {out:#?}");
        assert!(!out.out.is_empty(), "{args:?}");
    }
    assert!(k.run(&a.token, &["help", "submit"]).await.out.contains("The manifest is JSON Lines"));
    // signing out with nothing signed in here touches nothing
    assert_eq!(k.run_with(None, None, &["logout"], &[]).await.ok(), "signed out (nothing was signed in)\n");
}
