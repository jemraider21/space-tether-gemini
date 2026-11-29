use space_tether_common::{APP_ID, paths};

fn main() -> anyhow::Result<()> {
    let sock = paths::watch_socket_path()?;
    println!(
        "Space Tether Watch Applet ({APP_ID}) — Phase 4 libcosmic applet placeholder\n\
         IPC socket: {}",
        sock.display()
    );
    Ok(())
}
