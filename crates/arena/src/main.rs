use std::path::PathBuf;

use anyhow::Result;
use arena::{run_native, LaunchArgs};

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut args = LaunchArgs::default();
    let mut cli = std::env::args_os().skip(1);
    while let Some(arg) = cli.next() {
        let s = arg.to_string_lossy();
        match s.as_ref() {
            "--match" | "--fight" => args.autostart_match = true,
            "--p1" => {
                if let Some(p) = cli.next() {
                    args.custom_p1 = Some(PathBuf::from(p));
                }
            }
            "--p2" => {
                if let Some(p) = cli.next() {
                    args.custom_p2 = Some(PathBuf::from(p));
                }
            }
            other if args.custom_p1.is_none() => args.custom_p1 = Some(PathBuf::from(other)),
            other if args.custom_p2.is_none() => args.custom_p2 = Some(PathBuf::from(other)),
            _ => {}
        }
    }

    run_native(args)
}
