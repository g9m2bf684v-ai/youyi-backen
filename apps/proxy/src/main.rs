mod logging;
mod runtime;

use std::{env, path::Path};

use anyhow::{Context, Result, ensure};

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let command = args
        .next()
        .context("usage: youyi run|check --config FILE")?;
    if command == "--version" || command == "-V" {
        println!("youyi {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    // Management commands stay in the installer/wrapper so there is exactly
    // one implementation. The binary delegates when invoked directly.
    const MANAGEMENT: &[&str] = &[
        "install",
        "add",
        "update",
        "start",
        "stop",
        "restart",
        "status",
        "log",
        "config",
        "uninstall",
    ];
    if let Some(name) = command.to_str().filter(|name| MANAGEMENT.contains(name)) {
        let wrapper = Path::new("/usr/local/bin/youyi");
        ensure!(
            wrapper.exists(),
            "{name} is handled by the management wrapper; install it with install.sh first"
        );
        let current = env::current_exe()?;
        ensure!(
            current.canonicalize()? != wrapper.canonicalize()?,
            "the management wrapper points at this binary; run install.sh"
        );
        let status = std::process::Command::new(wrapper)
            .args(env::args_os().skip(1))
            .status()
            .context("run the management wrapper")?;
        std::process::exit(status.code().unwrap_or(1));
    }
    ensure!(
        args.next().is_some_and(|argument| argument == "--config"),
        "expected --config FILE"
    );
    let path = args.next().context("missing config path")?;
    ensure!(args.next().is_none(), "unexpected argument");
    let path = Path::new(&path);
    proxy_core::security::init_crypto();
    let config = proxy_config::load(path)?;
    logging::init(config.logging.level)?;
    let prepared = runtime::prepare(config, path)
        .await
        .with_context(|| format!("prepare {}", path.display()))?;
    if command == "check" {
        println!("configuration is valid");
        return Ok(());
    }
    ensure!(command == "run", "expected run or check");
    runtime::run(prepared).await
}
