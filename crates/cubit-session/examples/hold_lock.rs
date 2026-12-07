//! Holds a world's session.lock for a number of seconds, for checking that
//! the game refuses to open a world Cubit is editing.
//!
//!   cargo run -p cubit-session --example hold_lock -- <world folder> <seconds>

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [world, seconds] = args.as_slice() else {
        return Err("usage: hold_lock <world folder> <seconds>".into());
    };
    let lock = cubit_session::WorldLock::acquire(std::path::Path::new(world))?;
    println!("holding {}", lock.world().display());
    std::thread::sleep(std::time::Duration::from_secs(seconds.parse()?));
    Ok(())
}
