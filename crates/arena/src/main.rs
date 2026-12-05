use anyhow::Result;
use arena::{run_native, LaunchArgs};

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut args = LaunchArgs::default();
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--match" | "--fight" => args.autostart_match = true,
            _ => {}
        }
    }

    run_native(args)
}
