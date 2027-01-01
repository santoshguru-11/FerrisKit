//! The `ferriskit` command in the Python package: runs the `fk` next to it.
//! MCP clients start the server with `uvx ferriskit mcp`, which needs a command with the package's name.
use std::process::{exit, Command};

fn main() {
    // The real path, because `uv tool install` links here from another folder.
    let fk = std::env::current_exe().and_then(|me| me.canonicalize()).map(|me| me.with_file_name(format!("fk{}", std::env::consts::EXE_SUFFIX)));
    let run = fk.and_then(|fk| {
        let mut command = Command::new(fk);
        command.args(std::env::args_os().skip(1));
        // Become `fk` where possible, so that stopping this stops it.
        #[cfg(unix)]
        return Err::<std::process::ExitStatus, _>(std::os::unix::process::CommandExt::exec(&mut command));
        #[cfg(not(unix))]
        command.status()
    });
    match run {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("could not run fk: {error}");
            exit(1);
        }
    }
}
