//! The host of a world the Bedrock game made, read: against the corpus's
//! game-made world (tools/corpus; skipped where the corpus is not there).
//! `tools/gate/bedrock-players.mjs` has the game judge a server player.

use std::path::PathBuf;

fn game_world() -> Option<PathBuf> {
    let corpus = std::env::var_os("CUBIT_CORPUS").map(PathBuf::from).or_else(|| {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Cubit").join("corpus"))
    })?;
    Some(corpus.join("bedrock").join("worlds").join("game-1.26.70")).filter(|w| w.is_dir())
}

#[test]
fn the_host_of_a_game_made_world_is_read() {
    let Some(folder) = game_world() else {
        eprintln!("no game-made Bedrock world in the corpus; skipped");
        return;
    };
    let world = cubit_bedrock::World::open(&folder).unwrap();
    let players = world.players().unwrap();
    assert_eq!(players.len(), 1, "the game wrote its host only");
    let host = &players[0];
    assert!(host.host && host.key == cubit_bedrock::players::LOCAL_PLAYER && host.server_id().is_none());
    // Stored at the eyes, 1.62001 above the feet, as the game keeps every player.
    let (feet, pos) = (host.feet().unwrap(), host.position().unwrap());
    assert!((pos[1] - feet[1] - f64::from(cubit_bedrock::players::PLAYER_EYES)).abs() < 1e-4);
    assert_eq!(host.dimension(), Some(0));
    assert_eq!(host.game_mode(), Some(5), "the world's default");
    assert_eq!(host.attribute("minecraft:health"), Some(20.0));
    assert_eq!(host.attribute("minecraft:player.level"), Some(0.0));
    assert_eq!(host.spawn(), None, "no spawn point of their own");
    assert!(host.items().is_empty(), "the host carries nothing");
}
