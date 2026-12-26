//! `codeatlas visualize`: writes the graphs to one HTML file.

use crate::args::PathArg;
use crate::commands::select;
use crate::{Outcome, Session};
use anyhow::Context;
use codeatlas_analysis::Project;
use codeatlas_service::render_page;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn visualize(
    session: &Session,
    path: &PathArg,
    output: Option<&Path>,
    no_open: bool,
    focus: Option<&str>,
    nonce: Option<String>,
) -> anyhow::Result<Outcome> {
    let project = session.open(path.path.as_deref())?;
    let focus = focus
        .map(|f| select(&project, f))
        .transpose()?
        .map(|s| s.id);
    let nonce = nonce.unwrap_or_else(fresh_nonce);
    let page = render_page(project.analysis(), &project.name(), focus, &nonce)?;
    if output == Some(Path::new("-")) {
        return Ok(page.into());
    }
    let file = match output {
        Some(file) => file.to_path_buf(),
        None => temporary_file(&project)?,
    };
    std::fs::write(&file, page).with_context(|| format!("could not write {}", file.display()))?;
    if !no_open && let Err(error) = open_in_browser(&file) {
        session.note(&format!("Could not open a browser: {error}"));
    }
    Ok(format!("{}\n", file.display()).into())
}

fn fresh_nonce() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{now:x}{:x}", std::process::id())
}

/// The page contains names and signatures from the repository, so it goes
/// into a directory that other users cannot read.
fn temporary_file(project: &Project) -> anyhow::Result<PathBuf> {
    let directory = std::env::temp_dir().join(format!("codeatlas-{}", fresh_nonce()));
    // Only Unix changes the builder before using it.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&directory)
        .context("could not create a temporary directory")?;
    let name: String = project
        .name()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    Ok(directory.join(format!("{name}.html")))
}

fn open_in_browser(file: &Path) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        // Explorer opens the default handler without involving a shell.
        Command::new("explorer")
    } else {
        Command::new("xdg-open")
    };
    command
        .arg(std::path::absolute(file)?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}
