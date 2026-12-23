//! The core with an aide beside the agent, both scripted: who is sent what, and what the screen
//! shows of the aide.

use agent::Script;

use super::review::{PLAN, SHOW, script};
use super::{Bench, completed, text};

/// A bench walked to the first piece, with the agent's script given one more turn and this aide.
async fn walked(agent: &Script, aide: &Script) -> Bench {
    let mut bench = Bench::aided(agent.clone(), aide.clone()).await;
    bench.line("Review lib.rs and scale.rs.").await;
    assert!(bench.call("propose_plan", PLAN).await.is_ok());
    bench.settle().await;
    bench.line("/begin").await;
    assert!(bench.call("show", SHOW).await.is_ok());
    bench.settle().await;
    bench.drain().await;
    bench
}

#[tokio::test]
async fn the_aide_hears_its_errands_alone_and_the_agent_what_the_owner_says() {
    let agent = script().turn([text("It is sound.")], completed());
    let aide = Script::new()
        .turn([text("==M-,== goes back a step.")], completed())
        .turn([text("Nothing calls `convert`.")], completed());
    let mut bench = walked(&agent, &aide).await;
    let told = agent.heard().len();

    bench.line("/help how do I go back").await;
    bench.drain().await;
    assert_eq!(
        aide.heard(),
        ["The owner asks how to use quack: how do I go back"]
    );
    assert!(
        bench.said().contains("✧ M-, goes back a step."),
        "{}",
        bench.said()
    );

    bench.line("/dig what calls convert").await;
    bench.drain().await;
    let errand = &aide.heard()[1];
    assert!(
        errand.starts_with(
            "The owner asks to dig: \"what calls convert\". The code pane shows lines 1 to 8 of \
             lib.rs."
        ),
        "{errand}"
    );
    assert!(
        bench.said().contains("✧ Nothing calls convert."),
        "{}",
        bench.said()
    );
    let laid = r#"{"path": "scale.rs", "first": 18, "last": 22, "title": "convert"}"#;
    assert!(bench.call("lay", laid).await.is_ok());
    assert_eq!(agent.heard().len(), told, "{:?}", agent.heard());

    // What the owner says goes to the agent, with what the aide did, and never to the aide.
    bench.line("Is the conversion sound?").await;
    bench.settle().await;
    bench.drain().await;
    assert_eq!(aide.heard().len(), 2, "{:?}", aide.heard());
    let heard = agent.heard();
    let last = heard.last().unwrap();
    assert!(
        last.starts_with(
            "[tool] The owner sent their aide to find code, and it put \"convert\", lines 18 to \
             22 of scale.rs, on the code pane"
        ),
        "{last}"
    );
    assert!(last.ends_with("Is the conversion sound?"), "{last}");
}

#[tokio::test]
async fn a_name_one_place_defines_is_dug_into_with_no_agent_at_all() {
    let agent = script();
    let aide = Script::new();
    let mut bench = walked(&agent, &aide).await;
    let told = agent.heard().len();
    bench.line("/dig warmer").await;
    bench.drain().await;
    assert_eq!(agent.heard().len(), told, "{:?}", agent.heard());
    assert_eq!(aide.heard(), [""; 0]);
    let screen = bench.text();
    assert!(
        screen.contains("pub fn warmer(a: f64, b: f64) -> f64 {"),
        "{screen}"
    );
    assert!(
        screen.contains("the Celsius newtype › ▸ warmer"),
        "{screen}"
    );
}
