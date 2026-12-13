//! The client binary (architecture section 2, "app-client").
//!
//! Usage: `lactose-app-client --shaders DIR [--packs DIR] [--cache FILE] [--seconds N]
//! [--time-scale THOUSANDTHS] [--minimised] [--stamps FILE]` runs paced until the window is
//! closed or `N` seconds have passed, at the time scale given, the window minimised, and
//! `frame-pace`'s stamps written to `FILE`;
//! `lactose-app-client --shaders DIR [--packs DIR] [--cache FILE] --fixed FRAMES DUMP` runs
//! decision 5.1's fixed-frame mode for `FRAMES` steps, writes the last frame's dump into the
//! directory `DUMP`, and holds the last frame to the CPU reference. `DIR` for `--shaders` is
//! the cooked shaders' directory, which `cargo xtask gpu` writes under `target/gpu/shaders`.
//! In either mode `--backend metal` or `--backend vulkan` makes the device on that backend,
//! Metal where it is not given on macOS and Vulkan elsewhere (`Backend::DEFAULT`); Metal off
//! macOS fails the run `Unsupported` before the window is made. The cache file is
//! `pipeline-cache-metal.bin` or `pipeline-cache-vulkan.bin`, the backend's, in the working
//! directory unless named. `--adapter NAME` makes the device on the adapter whose name
//! contains `NAME`, the backend's first where it is not given, and `--extra-present-passes N`,
//! a test and measurement knob, makes each present draw its image `N` more times
//! (`Options::extra_present_passes`). A flag given twice, a paced mode's flag with `--fixed`,
//! an empty adapter name, a backend that is empty or neither `metal` nor `vulkan`, or a time
//! scale of zero is refused with the usage, as is an unknown flag.
//!
//! Prints the outcome and exits 0; exits 1 with the error, the backend's `NotFound` for an
//! adapter no device's name contains among them, or 1 where a validator sent any message. A
//! panic aborts through `lactose-app`'s crash hook, which writes its report to stderr and to
//! the directory `LACTOSE_CRASH_DIR` names, `crash` in the working directory where it is
//! unset or empty.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use lactose_app::install_crash_hook;
use lactose_app_client::{Backend, Mode, Options, install_log, run};
use lactose_sim::TimeScale;

fn usage() -> ExitCode {
    eprintln!(
        "usage: lactose-app-client --shaders DIR [--packs DIR] [--cache FILE] \
         [--backend metal|vulkan] [--adapter NAME] [--extra-present-passes N] \
         [[--seconds N] [--time-scale THOUSANDTHS] [--minimised] [--stamps FILE] \
         | --fixed FRAMES DUMP]"
    );
    ExitCode::from(2)
}

/// The options, or `None` for an unknown flag, a flag without its values, a flag given
/// twice, a paced mode's flag with `--fixed`, an empty adapter name, a backend other than
/// `metal` or `vulkan`, or a time scale of zero.
fn parse(mut args: impl Iterator<Item = String>) -> Option<Options> {
    let mut shaders = None;
    let mut packs = None;
    let mut cache = None;
    let mut seconds = None;
    let mut scale = None;
    let mut minimised = None;
    let mut stamps = None;
    let mut fixed = None;
    let mut extra = None;
    let mut adapter = None;
    let mut backend = None;
    // Each flag is set once: a second sets nothing and fails the parse.
    fn once<T>(slot: &mut Option<T>, value: T) -> Option<()> {
        slot.replace(value).is_none().then_some(())
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--shaders" => once(&mut shaders, PathBuf::from(args.next()?))?,
            "--packs" => once(&mut packs, PathBuf::from(args.next()?))?,
            "--cache" => once(&mut cache, PathBuf::from(args.next()?))?,
            // An empty name is a part of every adapter's, so it would choose none.
            "--adapter" => once(&mut adapter, args.next().filter(|name| !name.is_empty())?)?,
            "--backend" => {
                let named = match args.next()?.as_str() {
                    "metal" => Backend::Metal,
                    "vulkan" => Backend::Vulkan,
                    _ => return None,
                };
                once(&mut backend, named)?;
            }
            "--seconds" => once(&mut seconds, args.next()?.parse().ok()?)?,
            "--time-scale" => {
                let thousandths = args.next()?.parse().ok().filter(|&n: &u32| n > 0)?;
                once(&mut scale, TimeScale { thousandths })?;
            }
            "--minimised" => once(&mut minimised, true)?,
            "--stamps" => once(&mut stamps, PathBuf::from(args.next()?))?,
            "--extra-present-passes" => once(&mut extra, args.next()?.parse().ok()?)?,
            "--fixed" => {
                let frames = args.next()?.parse().ok()?;
                once(&mut fixed, Mode::Fixed { frames, dump: PathBuf::from(args.next()?) })?;
            }
            _ => return None,
        }
    }
    let paced = seconds.is_some() || scale.is_some() || minimised.is_some() || stamps.is_some();
    let mode = match fixed {
        Some(_) if paced => return None,
        Some(fixed) => fixed,
        None => Mode::Paced { seconds, scale, minimised: minimised.is_some(), stamps },
    };
    let backend = backend.unwrap_or(Backend::DEFAULT);
    Some(Options {
        backend,
        shaders: shaders?,
        packs,
        cache: cache.unwrap_or_else(|| PathBuf::from(backend.default_cache())),
        adapter,
        mode,
        extra_present_passes: extra.unwrap_or(0),
    })
}

fn crash_dir() -> PathBuf {
    std::env::var_os("LACTOSE_CRASH_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| PathBuf::from("crash"), PathBuf::from)
}

fn main() -> ExitCode {
    install_crash_hook("lactose-app-client", Some(crash_dir()));
    let Some(options) = parse(std::env::args().skip(1)) else {
        let _ = install_log(false);
        return usage();
    };
    let stamps = matches!(options.mode, Mode::Paced { stamps: Some(_), .. });
    if !install_log(stamps) && stamps {
        eprintln!("lactose-app-client: a log was installed before `install_log`: no recorders");
        return ExitCode::FAILURE;
    }
    match run(options) {
        Ok(outcome) => {
            println!("{outcome:?}");
            if outcome.messages == 0 {
                ExitCode::SUCCESS
            } else {
                eprintln!("lactose-app-client: the validators sent {} messages", outcome.messages);
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            eprintln!("lactose-app-client: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use lactose_sim::TimeScale;

    use lactose_app_client::Backend;

    use super::{Mode, Options, parse};

    fn parsed(args: &[&str]) -> Option<Options> {
        parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn a_flag_given_twice_or_both_modes_are_refused() {
        let paced = parsed(&["--shaders", "s", "--seconds", "3"]).expect("paced");
        assert!(matches!(paced.mode, Mode::Paced { seconds: Some(3), .. }));
        let fixed = parsed(&["--fixed", "600", "d", "--shaders", "s"]).expect("fixed");
        assert!(matches!(fixed.mode, Mode::Fixed { frames: 600, .. }));
        let plain = parsed(&["--shaders", "s"]).expect("the defaults");
        assert!(matches!(
            plain.mode,
            Mode::Paced { seconds: None, scale: None, minimised: false, stamps: None }
        ));
        assert!(parsed(&["--shaders", "s", "--shaders", "t"]).is_none());
        assert!(parsed(&["--shaders", "s", "--cache", "a", "--cache", "b"]).is_none());
        assert!(parsed(&["--shaders", "s", "--packs", "a", "--packs", "b"]).is_none());
        assert!(parsed(&["--shaders", "s", "--seconds", "3", "--seconds", "4"]).is_none());
        assert!(parsed(&["--shaders", "s", "--seconds", "3", "--fixed", "6", "d"]).is_none());
        assert!(parsed(&["--seconds", "3"]).is_none(), "no shaders");
        assert_eq!(plain.extra_present_passes, 0, "none unless asked");
        let extra = parsed(&["--shaders", "s", "--extra-present-passes", "40"]).expect("extra");
        assert_eq!(extra.extra_present_passes, 40);
        let fixed = parsed(&["--fixed", "6", "d", "--shaders", "s", "--extra-present-passes", "2"]);
        assert_eq!(fixed.map(|fixed| fixed.extra_present_passes), Some(2), "beside --fixed");
        let twice =
            ["--shaders", "s", "--extra-present-passes", "1", "--extra-present-passes", "2"];
        assert!(parsed(&twice).is_none());
        assert!(parsed(&["--shaders", "s", "--extra-present-passes", "many"]).is_none());
    }

    #[test]
    fn the_adapter_is_taken_in_both_modes_and_none_unless_given() {
        assert_eq!(parsed(&["--shaders", "s"]).expect("the defaults").adapter, None);
        let paced = parsed(&["--shaders", "s", "--adapter", "Radeon(TM)", "--seconds", "3"]);
        assert_eq!(paced.and_then(|paced| paced.adapter).as_deref(), Some("Radeon(TM)"));
        let fixed = parsed(&["--fixed", "6", "d", "--adapter", "RTX 4070", "--shaders", "s"]);
        assert_eq!(fixed.and_then(|fixed| fixed.adapter).as_deref(), Some("RTX 4070"));
        assert!(parsed(&["--shaders", "s", "--adapter", "a", "--adapter", "b"]).is_none());
        assert!(parsed(&["--shaders", "s", "--adapter", ""]).is_none(), "an empty name");
        assert!(parsed(&["--shaders", "s", "--adapter"]).is_none(), "no name");
    }

    #[test]
    fn the_backend_is_taken_in_both_modes_and_the_default_unless_given() {
        let plain = parsed(&["--shaders", "s"]).expect("the defaults");
        assert_eq!(plain.backend, Backend::DEFAULT);
        assert_eq!(plain.cache, std::path::Path::new(Backend::DEFAULT.default_cache()));
        let paced = parsed(&["--shaders", "s", "--backend", "vulkan", "--seconds", "3"]);
        let paced = paced.expect("vulkan, paced");
        assert_eq!(paced.backend, Backend::Vulkan);
        assert_eq!(paced.cache, std::path::Path::new("pipeline-cache-vulkan.bin"));
        let fixed = parsed(&["--fixed", "6", "d", "--backend", "metal", "--shaders", "s"]);
        let fixed = fixed.expect("metal, fixed");
        assert_eq!(fixed.backend, Backend::Metal);
        assert_eq!(fixed.cache, std::path::Path::new("pipeline-cache-metal.bin"));
        let named = parsed(&["--shaders", "s", "--backend", "metal", "--cache", "c"]);
        assert_eq!(named.map(|named| named.cache), Some("c".into()), "a cache named is kept");
        let twice = ["--shaders", "s", "--backend", "metal", "--backend", "metal"];
        assert!(parsed(&twice).is_none(), "given twice");
        assert!(parsed(&["--shaders", "s", "--backend", ""]).is_none(), "empty");
        assert!(parsed(&["--shaders", "s", "--backend", "Metal"]).is_none(), "unknown");
        assert!(parsed(&["--shaders", "s", "--backend", "dx12"]).is_none(), "unknown");
        assert!(parsed(&["--shaders", "s", "--backend"]).is_none(), "no name");
    }

    #[test]
    fn the_paced_flags_are_taken_and_refused_beside_the_fixed_mode() {
        let args = [
            "--shaders",
            "s",
            "--time-scale",
            "499",
            "--minimised",
            "--stamps",
            "f",
            "--seconds",
            "60",
        ];
        let Some(Options { mode: Mode::Paced { seconds, scale, minimised, stamps }, .. }) =
            parsed(&args)
        else {
            panic!("the paced flags were refused");
        };
        assert_eq!(seconds, Some(60));
        assert_eq!(scale, Some(TimeScale { thousandths: 499 }));
        assert!(minimised);
        assert_eq!(stamps.as_deref(), Some(std::path::Path::new("f")));
        for flag in [&["--time-scale", "499"][..], &["--minimised"], &["--stamps", "f"]] {
            let mut args = vec!["--shaders", "s", "--fixed", "6", "d"];
            args.extend(flag);
            assert!(parsed(&args).is_none(), "{flag:?} beside --fixed");
        }
        assert!(parsed(&["--shaders", "s", "--time-scale", "0"]).is_none(), "a scale of zero");
        assert!(parsed(&["--shaders", "s", "--minimised", "--minimised"]).is_none());
    }
}
