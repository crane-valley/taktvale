//! Interactive setup and headless entry point for a private room.
use std::{
    env,
    io::{self, Write},
    path::Path,
};
use taktvale_action::online;

fn prompt(label: &str) -> io::Result<String> {
    print!("  {label} > ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let value = line.trim().trim_matches('"');
    if value.is_empty() || value.len() > 4096 || value.starts_with("--") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a value",
        ));
    }
    Ok(value.to_owned())
}

fn path(label: &str) -> io::Result<String> {
    let value = prompt(label)?;
    if !Path::new(&value).is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Use an absolute path outside the kit",
        ));
    }
    Ok(value)
}

fn select(label: &str, options: &[&str]) -> io::Result<String> {
    let index = prompt(label)?
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1));
    index
        .and_then(|n| options.get(n))
        .map(|s| s.to_string())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Select a number from the list"))
}

fn lobby() -> io::Result<()> {
    println!("\n  TAKTVALE   /   PRIVATE PLAY\n");
    println!("  1   Create invitations     2   Host a new world");
    let join = if cfg!(windows) {
        "Join as a player"
    } else {
        "Join a guided expedition"
    };
    println!("  3   Resume a world         4   {join}");
    println!("  5   Run a relay\n");
    println!("  Use full folder paths outside the kit. You can drag a folder here.");
    println!("  Keep all keys private. Give each player only their own folder.\n");
    let action = select(
        "Choose 1 to 5",
        &["provision", "host", "resume", "play", "relay"],
    )?;
    match action.as_str() {
        "provision" => {
            let game = select(
                "1 Emberford co-op    2 Alder co-op    3 Alder race",
                &["emberford", "alder", "race"],
            )?;
            let count = if game == "race" {
                "2".into()
            } else {
                prompt("Number of players, 2 to 4")?
            };
            let target = path("New private invitation folder")?;
            online::run(&[action, game, count, target])?;
            println!("  Keep host for the host. Send relay only to your relay operator.");
            println!("  Open this menu again on the host, then on each player's computer.");
        }
        "relay" => {
            let folder = path("Relay identity folder")?;
            let address = prompt("Local listen IP and port")?;
            println!("  Type stop to disconnect the room and exit.");
            online::run(&[action, folder, "--listen".into(), address])?;
        }
        _ => {
            let host = action != "play";
            let folder = path(if host {
                "Host identity folder"
            } else {
                "Your player identity folder"
            })?;
            let recording = !host && Path::new(&folder).join("departure.json").is_file();
            if !cfg!(windows) && !host && !recording {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Use a Windows player for a settlement or race, or choose an expedition invitation",
                ));
            }
            let mut args = vec![action, folder];
            if host {
                args.push(path(if args[0] == "host" {
                    "New world folder"
                } else {
                    "Existing world folder"
                })?);
            }
            let direct = if host { "--listen" } else { "--direct" };
            let route = select("1 Direct LAN    2 Internet via relay", &[direct, "--relay"])?;
            let address = prompt(match route.as_str() {
                "--listen" => "Local LAN IP and port",
                "--direct" => "Host name or IP and port",
                _ => "Relay name or IP and port",
            })?;
            args.extend([route, address]);
            if recording {
                args.push(path("New expedition recording file (.json)")?);
                if !cfg!(windows) {
                    args.push("--guide".into());
                }
            }
            if host {
                println!("  Keep this host open. Type stop to save and exit.");
                if cfg!(windows) {
                    println!(
                        "  To play here too, open a second menu and join with a player folder."
                    );
                }
            }
            online::run(&args)?;
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if matches!(args.as_slice(), [option] if option == "lobby") {
        lobby()
    } else {
        online::run(&args)
    }
}
